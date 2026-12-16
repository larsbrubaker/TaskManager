//! Only change the current login domain. A launch override affects future
//! loads, so never bootstrap or stop an existing job here.
use super::Report;
use core_foundation::{
    array::CFArray,
    base::{CFType, TCFType},
    boolean::CFBoolean,
    data::CFData,
    dictionary::CFDictionary,
    propertylist,
    string::CFString,
};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, path::PathBuf, process::Command};
use taskmanager_core::platform::{
    inventory::{StartupChange, StartupItem},
    parse::reports::launch_overrides,
};

struct Definition {
    label: String,
    program: String,
    enabled: Option<bool>,
}

fn definition(data: &[u8]) -> Option<Definition> {
    let (raw, _) = propertylist::create_with_data(CFData::from_buffer(data), 0).ok()?;
    // SAFETY: CreateWithData returns an owned, non-null property list on success.
    let dict = unsafe { CFType::wrap_under_create_rule(raw) }.downcast::<CFDictionary>()?;
    let get = |key: &str| {
        let key = CFString::new(key);
        let ptr = *dict.find(key.as_CFTypeRef())?;
        // SAFETY: a parsed property list contains only CF property list objects.
        Some(unsafe { CFType::wrap_under_get_rule(ptr) })
    };
    let label = get("Label")?.downcast::<CFString>()?.to_string();
    if label.is_empty() || label.contains('/') || label.chars().any(char::is_control) {
        return None;
    }
    let program = get("Program")
        .or_else(|| get("BundleProgram"))
        .or_else(|| {
            let args = get("ProgramArguments")?.downcast::<CFArray>()?;
            let first = *args.get(0)?;
            // SAFETY: the first object remains owned by the parsed array during retain.
            Some(unsafe { CFType::wrap_under_get_rule(first) })
        })?
        .downcast::<CFString>()?
        .to_string();
    if program.is_empty() {
        return None;
    }
    let enabled = match get("Disabled") {
        None => Some(true),
        Some(value) => value.downcast::<CFBoolean>().map(|v| !bool::from(v)),
    };
    Some(Definition {
        label,
        program,
        enabled,
    })
}

pub(super) fn domain() -> String {
    // SAFETY: getuid takes no arguments and has no preconditions.
    format!("gui/{}", unsafe { libc::getuid() })
}

fn overrides(domain: &str) -> Option<HashMap<String, bool>> {
    let out = Command::new("/bin/launchctl")
        .args(["print-disabled", domain])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    launch_overrides(std::str::from_utf8(&out.stdout).ok()?)
}

pub fn read() -> Report {
    let mut roots = vec![
        (
            PathBuf::from("/Library/LaunchAgents"),
            "Login agent",
            true,
            true,
        ),
        (
            PathBuf::from("/Library/LaunchDaemons"),
            "Daemon",
            false,
            false,
        ),
        (
            PathBuf::from("/System/Library/LaunchAgents"),
            "System agent",
            true,
            false,
        ),
        (
            PathBuf::from("/System/Library/LaunchDaemons"),
            "System daemon",
            false,
            false,
        ),
    ];
    if let Some(home) = dirs::home_dir() {
        roots.push((home.join("Library/LaunchAgents"), "User", true, true));
    }
    scan(roots, overrides(&domain()), overrides("system"))
}

fn scan(
    roots: Vec<(PathBuf, &str, bool, bool)>,
    gui: Option<HashMap<String, bool>>,
    system: Option<HashMap<String, bool>>,
) -> Report {
    let mut report = Report {
        note: "Launch settings · Changes apply at next sign-in".into(),
        ..Default::default()
    };
    let mut counts = HashMap::new();
    for (root, group, agent, can_edit) in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "plist") {
                continue;
            }
            let Some(location) = path.to_str() else {
                continue;
            };
            let parsed = entry
                .file_type()
                .ok()
                .filter(|t| t.is_file())
                .and_then(|_| entry.metadata().ok())
                .filter(|m| m.len() <= 4 * 1024 * 1024)
                .and_then(|_| fs::read(&path).ok())
                .and_then(|bytes| definition(&bytes).map(|def| (def, bytes)));
            let Some((def, bytes)) = parsed else {
                report.rows.push([
                    path.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    group.into(),
                    "—".into(),
                    location.into(),
                ]);
                continue;
            };
            if agent {
                *counts.entry(def.label.clone()).or_insert(0usize) += 1;
            }
            let settings = if agent { gui.as_ref() } else { system.as_ref() };
            if let Some(enabled) =
                settings.and_then(|map| map.get(&def.label).copied().or(def.enabled))
            {
                report.startup.insert(
                    location.into(),
                    StartupItem {
                        revision: Sha256::digest(&bytes).into(),
                        enabled,
                        editable: can_edit && !def.label.starts_with("com.apple."),
                    },
                );
            }
            report
                .rows
                .push([def.label, group.into(), def.program, location.into()]);
        }
    }
    for row in &report.rows {
        if counts.get(&row[0]).is_some_and(|n| *n > 1) {
            if let Some(item) = report.startup.get_mut(&row[3]) {
                item.editable = false;
            }
        }
    }
    report
}

pub fn change(change: StartupChange) -> Result<Report, String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "Startup changes unavailable")?;
    apply(change, read, write_override)
}

fn write_override(action: &str, target: &str) -> Result<(), String> {
    let result = Command::new("/bin/launchctl")
        .args([action, target])
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "launchctl · {} · {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(())
}

fn apply(
    change: StartupChange,
    mut read: impl FnMut() -> Report,
    write: impl FnOnce(&str, &str) -> Result<(), String>,
) -> Result<Report, String> {
    if !change.matches(&read()) {
        return Err("Startup entry changed. Refresh and try again.".into());
    }
    let verb = if change.enabled { "enable" } else { "disable" };
    write(verb, &format!("{}/{}", domain(), change.row[0]))?;
    let report = read();
    // The override belongs to a label, so even a matching state can now
    // refer to a different definition or to more than one agent.
    if !report.rows.contains(&change.row)
        || report.startup.get(&change.row[3]).is_none_or(|s| {
            !s.editable || s.revision != change.revision || s.enabled != change.enabled
        })
    {
        return Err("Could not verify startup change. Refresh to check.".into());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PLIST: &str = r#"<plist version="1.0"><dict>
        <key>Label</key><string>org.example.sync</string>
        <key>ProgramArguments</key><array><string>/Applications/Sync Tool</string><string>--private</string></array>
        <key>Disabled</key><true/>
        </dict></plist>"#;

    #[test]
    fn settings_respect_overrides_unknown_states_and_ambiguous_labels() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("unrelated.plist");
        fs::write(&file, PLIST).unwrap();
        let read = |settings| {
            scan(
                vec![(root.path().to_owned(), "User", true, true)],
                settings,
                None,
            )
        };
        let base = read(Some(HashMap::new()));
        let row = &base.rows[0];
        assert_eq!(row[0], "org.example.sync");
        assert_eq!(row[2], "/Applications/Sync Tool");
        assert!(!base.startup[&row[3]].enabled);
        assert!(base.startup[&row[3]].editable);
        assert!(read(None).startup.is_empty());
        let explicit = read(Some(HashMap::from([(row[0].clone(), true)])));
        assert!(explicit.startup[&row[3]].enabled);
        fs::write(root.path().join("second.plist"), PLIST).unwrap();
        let ambiguous = read(Some(HashMap::new()));
        assert_eq!(ambiguous.rows.len(), 2);
        assert!(ambiguous.startup.values().all(|s| !s.editable));
        assert!(definition(PLIST.replace("org.example.sync", "bad/label").as_bytes()).is_none());
        assert!(definition(b"malformed").is_none());
    }

    #[test]
    fn verified_state_must_still_belong_to_the_reviewed_agent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("sync.plist");
        for ambiguous in [false, true] {
            fs::write(&path, PLIST).unwrap();
            let enabled = std::cell::Cell::new(false);
            let read = || {
                let settings = HashMap::from([("org.example.sync".to_string(), enabled.get())]);
                scan(
                    vec![(root.path().to_owned(), "User", true, true)],
                    Some(settings),
                    None,
                )
            };
            let before = read();
            let row = before.rows[0].clone();
            let request = StartupChange {
                revision: before.startup[&row[3]].revision,
                row,
                enabled: true,
            };
            let result = apply(request, read, |_, _| {
                enabled.set(true);
                if ambiguous {
                    fs::write(root.path().join("other.plist"), PLIST).unwrap();
                } else {
                    // Arguments are deliberately omitted from the visible row.
                    fs::write(&path, PLIST.replace("--private", "--changed")).unwrap();
                }
                Ok(())
            });
            assert_eq!(
                result.err().as_deref(),
                Some("Could not verify startup change. Refresh to check.")
            );
        }
    }

    // An override can outlive the test even after restoring the default.
    // Use only a disposable hosted machine and an unregistered label.
    #[test]
    fn hosted_macos_startup_override_round_trip() {
        if std::env::var("TASKMANAGER_CHECK_MAC_OVERRIDE").as_deref() != Ok("1") {
            return;
        }
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
        let root = tempfile::Builder::new()
            .prefix("override")
            .tempdir()
            .unwrap();
        let label = format!(
            "org.taskmanager.test.{}",
            root.path().file_name().unwrap().to_str().unwrap()
        );
        let domain = domain();
        assert!(!overrides(&domain).expect("GUI domain").contains_key(&label));
        assert!(!read().rows.iter().any(|row| row[0] == label));
        // The fixture stays outside every LaunchAgents directory. Nothing
        // is installed or loaded. The reader uses the real GUI overrides.
        let plist = PLIST
            .replace("org.example.sync", &label)
            .replace("<true/>", "<false/>");
        let path = root.path().join("fixture.plist");
        fs::write(&path, &plist).unwrap();
        let scan_fixture = || {
            scan(
                vec![(root.path().to_owned(), "User", true, true)],
                overrides(&domain),
                None,
            )
        };
        let mut report = scan_fixture();
        let row = report.rows[0].clone();
        let revision = report.startup[&row[3]].revision;
        for enabled in [false, true] {
            let request = StartupChange {
                revision,
                row: row.clone(),
                enabled,
            };
            assert!(request.matches(&report));
            report = apply(request, scan_fixture, write_override).unwrap();
            let fresh = scan_fixture();
            assert_eq!(fresh.startup[&row[3]].enabled, enabled);
            assert_eq!(fresh.startup, report.startup);
            assert_eq!(fs::read_to_string(&path).unwrap(), plist);
            eprintln!("Verified macOS startup override, enabled = {enabled}");
        }
    }

    #[test]
    fn only_confirmed_current_login_entries_can_change_and_require_readback() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("sync.plist"), PLIST).unwrap();
        let read = || {
            scan(
                vec![(root.path().to_owned(), "User", true, true)],
                Some(HashMap::new()),
                None,
            )
        };
        let before = read();
        let request = || StartupChange {
            revision: before.startup[&before.rows[0][3]].revision,
            row: before.rows[0].clone(),
            enabled: true,
        };
        let mut after = before.clone();
        after.startup.values_mut().next().unwrap().enabled = true;
        let mut reports = [before.clone(), after.clone()].into_iter();
        assert!(apply(
            request(),
            || reports.next().unwrap(),
            |verb, target| {
                assert_eq!(verb, "enable");
                assert_eq!(target, format!("{}/org.example.sync", domain()));
                Ok(())
            }
        )
        .is_ok());
        assert!(apply(request(), read, |_, _| Ok(())).is_err());
        assert!(apply(request(), read, |_, _| Err("Denied".into())).is_err());
        let mut replaced = before.clone();
        replaced.rows[0][2] = "different".into();
        let mut locked = before.clone();
        locked.startup.values_mut().next().unwrap().editable = false;
        for stale in [after, replaced, locked, Report::default()] {
            assert!(apply(
                request(),
                || stale.clone(),
                |_, _| panic!("unexpected write")
            )
            .is_err());
        }
    }
}

#[cfg(test)]
mod review;
