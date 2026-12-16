//! Parsers for local service, module and socket listings.
use crate::platform::inventory::Row;
pub fn launchctl(line: &str) -> Option<Row> {
    let mut cols = line.split_whitespace();
    let pid = cols.next()?;
    let running = pid.parse::<u32>().is_ok();
    if !running && pid != "-" {
        return None;
    }
    let (_, rest) = line.trim_start().split_once(char::is_whitespace)?;
    let (_, name) = rest.trim_start().split_once(char::is_whitespace)?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some(
        [
            name,
            if running { "Running" } else { "Idle" },
            if running { pid } else { "—" },
            "launchd",
        ]
        .map(String::from),
    )
}
pub fn module(line: &str) -> Option<Row> {
    let fields: Vec<_> = line.split_whitespace().collect();
    fields.first()?.parse::<usize>().ok()?;
    let id = *fields.get(5)?;
    let version = fields.get(6)?.trim_matches(['(', ')']);
    Some([id.rsplit('.').next()?, "Loaded", version, id].map(String::from))
}
/// The fourth field is the image size. The fifth is the wired allocation.
pub fn module_wired(line: &str) -> Option<u64> {
    byte_count(line.split_whitespace().nth(4)?)
}

fn byte_count(value: &str) -> Option<u64> {
    if let Some(hex) = value.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).ok()
    } else {
        value.parse().ok()
    }
}
/// The address is intentionally skipped. Link indices are scoped to this report.
pub fn module_details(line: &str) -> Option<super::super::inventory::LoadedModule> {
    let mut fields = line.split_whitespace();
    let index = fields.next()?.parse().ok()?;
    let references = fields.next()?.parse().ok();
    let image_size = byte_count(fields.nth(1)?);
    let uuid = fields
        .nth(3)
        .filter(|s| {
            s.len() == 36
                && s.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
        })
        .map(str::to_owned);
    let linked = line
        .split_once('<')
        .and_then(|(_, tail)| tail.trim_end().strip_suffix('>'))
        .and_then(|s| s.split_whitespace().map(|n| n.parse().ok()).collect());
    Some(super::super::inventory::LoadedModule {
        index,
        references,
        image_size,
        uuid,
        linked,
    })
}

#[test]
fn loaded_module_keeps_measured_zero_and_rejects_partial_links() {
    let prefix = "7 0 0x1234 0x800 0x40 org.example.driver (2.1)";
    let uuid = "01234567-89ab-cdef-0123-456789abcdef";
    let details = module_details(&format!("{prefix} {uuid} <18 6 2>")).unwrap();
    assert_eq!(details.uuid.as_deref(), Some(uuid));
    assert_eq!(details.image_size, Some(2048));
    assert_eq!(details.references, Some(0));
    assert_eq!(details.linked, Some(vec![18, 6, 2]));
    assert_eq!(
        module_details(&format!("{prefix} <>")).unwrap().linked,
        Some(vec![])
    );
    for ending in ["", " <4 2", " <4 ? 2>"] {
        assert!(module_details(&format!("{prefix}{ending}"))
            .unwrap()
            .linked
            .is_none());
    }
    let old = serde_json::json!({"wired":0,"vendor":"System","third_party":false,"extension":true,"path":null});
    let recorded: super::super::inventory::DriverInfo = serde_json::from_value(old).unwrap();
    assert!(recorded.module.is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headers_and_missing_fields() {
        assert!(launchctl("PID Status Label").is_none());
        assert_eq!(launchctl("- 0 org.demo.agent").unwrap()[1], "Idle");
        assert_eq!(
            module("1 12 0x0 0x2 0x4 com.demo.Audio (1.3) <3>").unwrap()[2],
            "1.3"
        );
        assert_eq!(
            module_wired("1 12 0x0 0x2 0x400 com.demo.Audio (1.3)"),
            Some(1024)
        );
        assert_eq!(module_wired("0 1 0 0 0 kernel"), Some(0));
        assert_eq!(module_wired("0 1 0 0 -- kernel"), None);
    }
}

/// systemctl --plain --no-legend, with the unit name and substate.
pub fn systemd(line: &str) -> Option<Row> {
    let mut fields = line.split_whitespace();
    let name = fields.next()?.strip_suffix(".service")?;
    let load = fields.next()?;
    let state = fields.nth(1)?;
    if load == "not-found" && state == "dead" {
        return None;
    }
    Some(
        [
            name,
            if state == "running" { "Running" } else { state },
            "—",
            "systemd",
        ]
        .map(String::from),
    )
}

/// Numeric endpoints from ss. The optional process field depends on visibility.
pub fn linux_socket(line: &str) -> Option<Row> {
    let mut fields = line.split_whitespace();
    let transport = match fields.next()? {
        "tcp" => "TCP",
        "udp" => "UDP",
        "u_str" | "u_dgr" | "u_seq" => "UNIX",
        _ => return None,
    };
    let state = match fields.next()? {
        "ESTAB" => "Established",
        "LISTEN" => "Listen",
        v => v,
    };
    let owner = line
        .split_once("users:((\"")
        .and_then(|(_, tail)| tail.split_once("\",pid="))
        .and_then(|(name, tail)| {
            Some(format!(
                "{name} · {}",
                tail.split(',').next()?.parse::<u32>().ok()?
            ))
        })
        .unwrap_or_else(|| "—".into());
    let local = fields.nth(2)?;
    if transport == "UNIX" {
        if !local.starts_with(['/', '@']) {
            return None;
        }
        let rest = &line[line.find(local)?..];
        let path = rest.split_once(" users:").map_or(rest, |(p, _)| p);
        let mut parts = path.split_whitespace();
        let mut name = parts.next()?.to_owned();
        for part in parts {
            if part.parse::<u64>().is_ok() {
                break;
            }
            name.push(' ');
            name.push_str(part);
        }
        return Some([owner, transport.into(), state.into(), name]);
    }
    let remote = fields.next()?;
    Some([
        owner,
        transport.into(),
        state.into(),
        format!("{local} -> {remote}"),
    ])
}

/// Local Windows provider emits exactly four sanitized, tab-separated fields.
pub fn windows_row(line: &str) -> Option<Row> {
    let fields: Vec<_> = line
        .trim_start_matches('\u{feff}')
        .split('\t')
        .map(|s| {
            if s.is_empty() {
                "—".to_owned()
            } else {
                s.to_owned()
            }
        })
        .collect();
    fields.try_into().ok()
}

#[cfg(test)]
mod cross_platform {
    use super::*;
    #[test]
    fn reports_accept_only_well_formed_rows() {
        assert_eq!(
            systemd("cups.service loaded active running Print").unwrap()[1],
            "Running"
        );
        assert_eq!(
            linux_socket(
                r#"tcp ESTAB 0 0 127.0.0.1:101 127.0.0.1:102 users:(("Chat",pid=32,fd=9))"#
            )
            .unwrap()[0],
            "Chat · 32"
        );
        assert_eq!(linux_socket("udp UNCONN 0 0 *:123 *:*").unwrap()[0], "—");
        let ipc = linux_socket(
            r#"u_str LISTEN 0 16 /tmp/my app.sock 123 * 0 users:(("My App",pid=4,fd=6))"#,
        )
        .unwrap();
        assert_eq!(ipc[0], "My App · 4");
        assert_eq!(ipc[3], "/tmp/my app.sock");
        assert!(linux_socket("u_str ESTAB 0 0 * 123 * 321").is_none());
        assert!(windows_row("partial\trow").is_none());
        assert_eq!(
            windows_row("Audio\tRunning\t\tService Manager").unwrap()[2],
            "—"
        );
    }
}

/// Default C-locale who output. Retain the terminal and local time, dropping
/// the optional remote host before storing or recording a report.
pub fn login(line: &str) -> Option<Row> {
    let mut fields = line.split('(').next()?.split_whitespace();
    let user = fields.next()?;
    let terminal = fields.next()?;
    let first = fields.next()?;
    let second = fields.next()?;
    let time = if second.contains(':') {
        format!("{first} {second}")
    } else {
        let clock = fields.next()?;
        if !clock.contains(':') {
            return None;
        }
        format!("{first} {second} {clock}")
    };
    Some([user.into(), "Signed in".into(), terminal.into(), time])
}

#[test]
fn login_records_keep_local_times_and_omit_remote_host() {
    assert_eq!(
        login("alice    console   Dec  9 08:34"),
        Some(["alice", "Signed in", "console", "Dec 9 08:34"].map(String::from))
    );
    assert_eq!(
        login("bob   pts/1  2026-12-10 13:47 (remote)"),
        Some(["bob", "Signed in", "pts/1", "2026-12-10 13:47"].map(String::from))
    );
    assert_eq!(login("bob pts/1"), None);
}

/// launchctl print-disabled includes both explicit overrides. Unknown output
/// cannot be treated as an empty set of overrides.
pub fn launch_overrides(text: &str) -> Option<std::collections::HashMap<String, bool>> {
    let body = text
        .trim()
        .strip_prefix("disabled services = {")?
        .strip_suffix('}')?;
    let mut settings = std::collections::HashMap::new();
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (key, state) = line.rsplit_once("=>")?;
        let key = key.trim().strip_prefix('"')?.strip_suffix('"')?;
        let enabled = match state.trim() {
            "enabled" | "false" => true,
            "disabled" | "true" => false,
            _ => return None,
        };
        if key.is_empty() || settings.insert(key.into(), enabled).is_some() {
            return None;
        }
    }
    Some(settings)
}

#[test]
fn explicit_launch_overrides_and_unavailable_output() {
    let states =
        launch_overrides("disabled services = {\n \"one\" => enabled\n \"two\" => disabled\n}")
            .unwrap();
    assert!(states["one"]);
    assert!(!states["two"]);
    assert!(launch_overrides("disabled services = {}")
        .unwrap()
        .is_empty());
    for invalid in [
        "",
        "Permission denied",
        "disabled services = {",
        "disabled services = { \"one\" => unknown }",
    ] {
        assert!(launch_overrides(invalid).is_none());
    }
}

#[test]
fn launch_labels_with_spaces_are_not_truncated() {
    assert_eq!(
        launchctl("345\t0\torg.example.sync tool").unwrap()[0],
        "org.example.sync tool"
    );
}

/// Only accept a loaded GUI job if launchd reports the same definition
/// and process we are about to present for confirmation.
pub fn launch_matches(text: &str, path: &str, pid: &str) -> bool {
    let mut source = None;
    let mut process = None;
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(" = ") else {
            continue;
        };
        match key {
            "path" if source.replace(value).is_some() => return false,
            "pid" if process.replace(value).is_some() => return false,
            _ => {}
        }
    }
    source == Some(path) && process.unwrap_or("—") == pid
}

pub struct Unit<'a> {
    pub row: Row,
    pub description: &'a str,
    pub controllable: bool,
}
/// Exact user unit name without the .service suffix. Reject patterns and options.
pub fn service_name(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-@:".contains(&c))
}

/// One record from systemctl show. Keep runtime and boot preferences separate.
pub fn service_unit(block: &str, user: bool) -> Option<Unit<'_>> {
    let mut fields = std::collections::HashMap::new();
    for line in block.lines().filter(|s| !s.trim().is_empty()) {
        let (key, value) = line.split_once('=')?;
        if fields.insert(key, value).is_some() {
            return None;
        }
    }
    let get = |key: &str| fields.get(key).copied().unwrap_or_default();
    let id = get("Id").strip_suffix(".service")?;
    let state = get("SubState");
    if id.is_empty() || state.is_empty() {
        return None;
    }
    let pid = get("MainPID").parse::<u32>().ok().filter(|p| *p != 0);
    // A dependency name can outlive its definition. systemctl still
    // emits these records with --all, even across manager scopes.
    if get("LoadState") == "not-found" && state == "dead" && pid.is_none() {
        return None;
    }
    let running = state == "running";
    let controllable = user
        && get("LoadState") == "loaded"
        && get("CanStart") == "yes"
        && get("CanStop") == "yes"
        && get("NeedDaemonReload") == "no"
        && get("RefuseManualStart") == "no"
        && get("RefuseManualStop") == "no"
        && !get("FragmentPath").is_empty()
        && service_name(id)
        && ((running && pid.is_some() && !get("InvocationID").is_empty())
            || (matches!(state, "dead" | "failed") && get("MainPID") == "0"));
    Some(Unit {
        row: [
            id.into(),
            match state {
                "running" => "Running",
                "dead" => "Stopped",
                _ => state,
            }
            .into(),
            pid.map_or_else(|| "—".into(), |n| n.to_string()),
            if user { "systemd · user" } else { "systemd" }.into(),
        ],
        description: get("Description"),
        controllable,
    })
}

#[test]
fn missing_systemd_dependencies_are_not_stopped_services() {
    let reference = "Id=systemd-remount-fs.service\nLoadState=not-found\nMainPID=0\nSubState=dead";
    assert!(service_unit(reference, true).is_none());
    for state in ["loaded", "masked", "error"] {
        let unit = reference.replace("not-found", state);
        let job = service_unit(&unit, false).unwrap();
        assert_eq!(job.row[1], "Stopped");
        assert!(!job.controllable);
    }
    // A unit file can disappear while the process is still alive.
    let running = reference
        .replace("MainPID=0", "MainPID=42")
        .replace("dead", "running");
    assert_eq!(service_unit(&running, true).unwrap().row[2], "42");
    assert!(systemd("missing.service not-found inactive dead Missing").is_none());
}

#[test]
fn service_identities_are_exact_and_manager_specific() {
    let sample="Id=sample.service\nDescription=Example = Sync\nLoadState=loaded\nMainPID=65\nSubState=running\nInvocationID=abcdef\nCanStart=yes\nCanStop=yes\nNeedDaemonReload=no\nRefuseManualStart=no\nRefuseManualStop=no\nFragmentPath=/etc/sample.service";
    let unit = service_unit(sample, true).unwrap();
    assert!(unit.controllable);
    assert_eq!(unit.description, "Example = Sync");
    assert_eq!(unit.row[2], "65");
    assert!(!service_unit(sample, false).unwrap().controllable);
    for bad in ["Id=*.service", "Id=-x.service", "Id=job?.service"] {
        assert!(
            !service_unit(&sample.replace("Id=sample.service", bad), true)
                .unwrap()
                .controllable
        );
    }
    assert!(
        !service_unit(&sample.replace("CanStop=yes", "CanStop=no"), true)
            .unwrap()
            .controllable
    );
    assert!(service_unit(&format!("{sample}\nMainPID=70"), true).is_none());
    let job = "gui/501/a = {\n path = /a b.plist\n pid = 46\n}";
    assert!(launch_matches(job, "/a b.plist", "46"));
    assert!(!launch_matches(job, "/a.plist", "46"));
    assert!(!launch_matches(job, "/a b.plist", "47"));
}

pub fn windows_service(line: &str) -> Option<(Row, Row)> {
    let [display, state, pid, name, description, mode, stop, path]: [&str; 8] = line
        .trim_start_matches('\u{feff}')
        .split('\t')
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    if display.is_empty()
        || name.is_empty()
        || name.chars().any(char::is_control)
        || state.is_empty()
    {
        return None;
    }
    let pid = pid.parse::<u32>().ok()?;
    let row = [
        display.to_owned(),
        state.to_owned(),
        if pid == 0 {
            "—".into()
        } else {
            pid.to_string()
        },
        name.to_owned(),
    ];
    Some((
        row,
        [description, mode, stop, path].map(|field| {
            if field.is_empty() {
                "—".into()
            } else {
                field.to_owned()
            }
        }),
    ))
}
#[test]
fn windows_service_preserves_the_scm_name_and_hides_launch_arguments() {
    let (row, meta) =
        windows_service("Files\tStopped\t0\tSyncSvc\tFile sync\tManual\tFalse\tprogram --option")
            .unwrap();
    assert_eq!(row, ["Files", "Stopped", "—", "SyncSvc"]);
    assert_eq!(meta[0], "File sync");
    assert!(windows_service("Files\tRunning\t1\t\tJob\tAuto\tTrue\tprogram").is_none());
}

/// Win32_StartupCommand describes registrations, not their enabled state.
/// Several distinct entries can have the same location.
pub fn windows_startup(text: &str) -> Result<crate::platform::inventory::Report, String> {
    use crate::platform::inventory::{Report, StartupSource};
    let mut report = Report {
        note: "Manage startup switches in Windows Settings.".into(),
        ..Default::default()
    };
    let mut sources = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let row = windows_row(line).ok_or("Unrecognized Windows startup listing")?;
        let location = row[3].trim().to_ascii_lowercase();
        let source = match location.split_once('\\').map(|(root, _)| root) {
            Some(
                "hklm" | "hkcu" | "hku" | "hkey_local_machine" | "hkey_current_user" | "hkey_users",
            ) => StartupSource::Registry,
            _ if matches!(
                location.as_str(),
                "startup" | "common startup" | "user startup"
            ) =>
            {
                StartupSource::Folder
            }
            _ => StartupSource::Other,
        };
        sources.push(source);
        report.rows.push(row);
    }
    report.startup_sources = Some(sources);
    Ok(report)
}

#[test]
fn windows_commands_retain_sources_without_inventing_switch_state() {
    use crate::platform::inventory::StartupSource::*;
    let report=windows_startup("\u{feff}Notes\tLee\tNotes.exe\tHKCU\\Run\r\nCalendar\tLee\tCalendar.exe\tHKCU\\Run\nMusic\t\tMusic.exe\tcommon Startup\nCloud\tLee\tCloud.exe\tStartup\nTool\t\t\tUnknown").unwrap();
    assert_eq!(
        report.startup_sources.unwrap(),
        [Registry, Registry, Folder, Folder, Other]
    );
    assert!(report.startup.is_empty());
    assert_eq!(report.rows[0][0], "Notes");
    assert_eq!(report.rows[2][1], "—");
    assert!(windows_startup("name\tmissing").is_err());
}
