//! Current-user packaged Windows apps with a Start menu entry.
use super::Report;
use sha2::{Digest, Sha256};
use taskmanager_core::platform::inventory::apps::{Application, PackageSource, Removal};

const UNAVAILABLE: &str = "Packaged apps unavailable";

pub(super) fn merge(mut desktop: Report, packages: Result<Report, String>) -> Report {
    if let Ok(report) = packages {
        desktop.rows.extend(report.rows);
        desktop.apps.extend(report.apps);
        desktop.note = "Desktop and packaged apps · estimated sizes".into();
    } else {
        desktop.note = UNAVAILABLE.into();
    }
    desktop
}

pub(super) fn identity(id: &str) -> Option<(&str, &str)> {
    let (name, version, resource) = registration(id)?;
    resource.is_empty().then_some((name, version))
}

// Some Windows components include a resource ID even when returned
// as Main. List these without issuing a removal revision for them.
pub(super) fn registration(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.split('_');
    let name = parts.next()?;
    let version = parts.next()?;
    let arch = parts.next()?;
    let resource = parts.next()?;
    let publisher = parts.next()?;
    ((3..=50).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && version.split('.').count() == 4
        && version.split('.').all(|v| {
            v.len() <= 5 && v.bytes().all(|b| b.is_ascii_digit()) && v.parse::<u16>().is_ok()
        })
        && matches!(arch, "x86" | "x64" | "arm" | "arm64" | "neutral" | "x86a64")
        && resource.len() <= 30
        && resource
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && publisher.len() == 13
        && publisher.bytes().all(|b| b.is_ascii_alphanumeric())
        && parts.next().is_none())
    .then_some((name, version, resource))
}

pub(super) fn parse(text: &str) -> Result<Report, String> {
    let mut report = Report::default();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next_back() != Some("TM-END") {
        #[cfg(test)]
        eprintln!("Package inventory did not finish");
        return Err(UNAVAILABLE.into());
    }
    let mut names = std::collections::HashMap::new();
    for line in lines {
        let fields: Vec<_> = line.split('\t').collect();
        let [id, title, publisher, signature, mode] = fields[..] else {
            #[cfg(test)]
            eprintln!("Unexpected package record width {}", fields.len());
            return Err(UNAVAILABLE.into());
        };
        let Some((name, version, resource)) = registration(id) else {
            #[cfg(test)]
            eprintln!(
                "Unexpected Windows package field lengths: {:?}",
                id.split('_').map(str::len).collect::<Vec<_>>()
            );
            return Err(UNAVAILABLE.into());
        };
        if title.trim().is_empty() || !matches!(mode, "allow" | "deny") {
            #[cfg(test)]
            eprintln!("Package record missing title or policy");
            return Err(UNAVAILABLE.into());
        }
        let mut eligible = resource.is_empty()
            && mode == "allow"
            && matches!(signature, "Store" | "Enterprise" | "Developer")
            && !publisher.trim().is_empty();
        if let Some(index) = names.insert(name.to_ascii_lowercase(), report.apps.len()) {
            report.apps[index].revision = None;
            eligible = false;
        }
        report
            .rows
            .push([title.into(), version.into(), "User".into(), id.into()]);
        report.apps.push(Application {
            package_source: PackageSource::Msix,
            package: Some(id.into()),
            identifier: name.into(),
            publisher: publisher.into(),
            revision: eligible.then(|| {
                Sha256::new()
                    .chain_update(b"MSIX\0")
                    .chain_update(line)
                    .finalize()
                    .into()
            }),
            ..Default::default()
        });
    }
    Ok(report)
}

pub(super) fn remove(
    choice: Removal,
    fresh: Report,
    run: impl FnOnce(&str) -> Result<(), String>,
    reload: impl FnOnce() -> Result<Report, String>,
) -> Result<Report, String> {
    let app = &fresh.apps[choice.verify(&fresh)?];
    let id = &choice.row[3];
    if app.package_source != PackageSource::Msix
        || app.package.as_ref() != Some(id)
        || identity(id).is_none()
        || !choice.related.is_empty()
    {
        return Err("Uninstall unavailable".into());
    }
    run(id)?;
    let after = reload().map_err(|_| "Removal finished. Refresh the application list.")?;
    if after.apps.iter().any(|a| {
        a.package_source == PackageSource::Msix
            && a.identifier.eq_ignore_ascii_case(&app.identifier)
    }) {
        return Err("Application changed. Refresh and review again.".into());
    }
    Ok(Report {
        note: "Uninstalled".into(),
        ..after
    })
}

#[cfg(windows)]
fn invoke(target: Option<&str>) -> Result<String, String> {
    use std::{os::windows::process::CommandExt, process::Command};
    let root = std::env::var_os("SystemRoot").ok_or("System folder unavailable")?;
    let system = std::path::PathBuf::from(root).join("System32");
    let mut cmd = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    let action = if let Some(id) = target {
        cmd.env("TM_REVIEWED_PACKAGE", id);
        "Remove-ReviewedPackage"
    } else {
        "Read-Inventory"
    };
    let script = include_str!("appx.ps1").to_owned() + "\n" + action;
    let output = cmd
        .current_dir(system)
        .creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|_| UNAVAILABLE)?;
    if !output.status.success() {
        #[cfg(test)]
        eprintln!("Package query exited with {}", output.status);
        return Err(UNAVAILABLE.into());
    }
    String::from_utf8(output.stdout).map_err(|_| UNAVAILABLE.into())
}

#[cfg(windows)]
pub(super) fn list() -> Result<Report, String> {
    parse(&invoke(None)?)
}

#[cfg(windows)]
pub(super) fn run(id: &str) -> Result<(), String> {
    if invoke(Some(id)).is_ok_and(|s| s.trim_start_matches('\u{feff}').trim() == "TM-REMOVED") {
        Ok(())
    } else {
        Err("Could not verify removal. Refresh the application list.".into())
    }
}

#[cfg(all(test, windows))]
mod hosted;

#[cfg(test)]
mod tests {
    use super::*;
    const ENTRY: &str =
        "Studio.Editor_3.2.0.0_x64__8wekyb3d8bbwe\tStudio Editor\tStudio Tools\tStore\tallow";
    fn listing(line: &str) -> Report {
        parse(&format!("{line}\r\nTM-END\r\n")).unwrap()
    }
    fn choice() -> Removal {
        let r = listing(ENTRY);
        Removal {
            row: r.rows[0].clone(),
            revision: r.apps[0].revision.unwrap(),
            related: vec![],
        }
    }
    #[test]
    fn partial_inventory_preserves_desktop_rows() {
        let mut desktop = Report::default();
        desktop
            .rows
            .push(["Desktop".into(), "1".into(), "Shared".into(), "—".into()]);
        desktop.apps.push(Application::default());
        let partial = merge(desktop, Err("failed".into()));
        assert_eq!(partial.note, UNAVAILABLE);
        assert_eq!(partial.rows[0][0], "Desktop");
        let full = merge(partial, Ok(listing(ENTRY)));
        assert_eq!(full.rows.len(), 2);
        assert_eq!(choice().verify(&full), Ok(1));
    }
    #[test]
    fn validates_complete_listing_and_current_user_identity() {
        let r = listing(ENTRY);
        assert_eq!(r.rows[0][2], "User");
        assert_eq!(r.apps[0].identifier, "Studio.Editor");
        assert_eq!(r.apps[0].package_source, PackageSource::Msix);
        assert!(parse(ENTRY).is_err());
        assert!(parse("TM-END\nmore").is_err());
        for bad in ["Studio.*", "Studio;Editor", "abc_def", ".."] {
            assert!(parse(&format!("{}\nTM-END", ENTRY.replace("Studio.Editor", bad))).is_err());
        }
        for signature in ["None", "System", "Unknown"] {
            assert!(listing(&ENTRY.replace("Store", signature)).apps[0]
                .revision
                .is_none());
        }
        let developer = listing(&ENTRY.replace("Store", "Developer"));
        assert!(developer.apps[0].revision.is_some());
        assert!(choice().verify(&developer).is_err());
        assert!(listing(&ENTRY.replace("allow", "deny")).apps[0]
            .revision
            .is_none());
    }
    #[test]
    fn resource_qualified_packages_remain_visible_but_cannot_be_removed() {
        let qualified = ENTRY
            .replace("Studio.Editor", "Studio.Reader")
            .replace("_x64__", "_neutral_neutral_");
        let report = listing(&format!("{qualified}\n{ENTRY}"));
        assert_eq!(report.apps.len(), 2);
        assert_eq!(report.apps[0].identifier, "Studio.Reader");
        assert!(report.apps[0].revision.is_none());
        assert!(identity(&report.rows[0][3]).is_none());
        assert_eq!(choice().verify(&report), Ok(1));
        for invalid in ["one/two", "hello*", &"a".repeat(31)] {
            assert!(parse(&format!(
                "{}\nTM-END",
                qualified.replace("_neutral_neutral_", &format!("_x64_{invalid}_"))
            ))
            .is_err());
        }
    }

    #[test]
    fn changed_or_ambiguous_packages_never_run() {
        for line in [
            ENTRY.replace("Tools", "Inc"),
            ENTRY.replace("allow", "deny"),
            ENTRY.replace("3.2", "3.3"),
            format!("{ENTRY}\n{ENTRY}"),
            format!("{ENTRY}\n{}", ENTRY.replace("3.2", "3.3")),
        ] {
            assert!(remove(choice(), listing(&line), |_| panic!(), || panic!()).is_err());
        }
    }
    #[test]
    fn requires_success_and_verified_refresh() {
        let run = |id: &str| {
            assert_eq!(id, choice().row[3]);
            Ok(())
        };
        assert!(remove(
            choice(),
            listing(ENTRY),
            |_| Err("failed".into()),
            || panic!()
        )
        .is_err());
        assert!(remove(choice(), listing(ENTRY), run, || Err("unavailable".into())).is_err());
        assert!(remove(choice(), listing(ENTRY), run, || Ok(listing(ENTRY))).is_err());
        assert!(remove(choice(), listing(ENTRY), run, || Ok(listing(
            &ENTRY.replace("3.2", "3.3")
        )))
        .is_err());
        let after = remove(choice(), listing(ENTRY), run, || parse("TM-END")).unwrap();
        assert_eq!(after.note, "Uninstalled");
    }

    // Exercise the actual PowerShell functions with no access to real AppX commands.
    #[test]
    fn powershell_reviews_exactly_one_removable_start_app() {
        let functions = include_str!("appx.ps1")
            .replace("Get-StartApps", "Get-MockStartApps")
            .replace("Get-AppxPackage", "Get-MockPackage")
            .replace("Remove-AppxPackage", "Remove-MockPackage");
        let fixture = r#"
$family = 'Studio.Editor_8wekyb3d8bbwe'
$script:blocked = $true
$script:development = $false
$script:signature = 'Developer'
$script:removed = $false
function Get-MockStartApps {
    [PSCustomObject]@{AppID=($family+'!App');Name='Studio Editor'}
}
function Get-MockPackage {
    if (!$script:removed) {
        [PSCustomObject]@{
            PackageFullName=$env:TM_REVIEWED_PACKAGE;PackageFamilyName=$family
            Publisher='Studio Tools'; SignatureKind=$script:signature;Status='Ok'
            IsDevelopmentMode=$script:development;NonRemovable=$script:blocked
            IsFramework=$false;IsResourcePackage=$false;IsBundle=$false
        }
    }
}
function Remove-MockPackage($Package) {
    if ($Package -cne $env:TM_REVIEWED_PACKAGE) { throw 'Wrong target' }
    $script:removed = $true
}
try { Remove-ReviewedPackage } catch {}
if ($script:removed) { throw 'Protected package removed' }
$script:blocked=$false
$script:development=$true
try { Remove-ReviewedPackage } catch {}
if ($script:removed) { throw 'Development registration removed' }
$script:development=$false
$script:signature='None'
try { Remove-ReviewedPackage } catch {}
if ($script:removed) { throw 'Unsigned package removed' }
$script:signature='Developer'
Read-Inventory
Remove-ReviewedPackage
"#;
        let Some(exe) = super::super::test_shell() else {
            return;
        };
        let out = std::process::Command::new(exe)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &(functions + fixture),
            ])
            .env("TM_REVIEWED_PACKAGE", &choice().row[3])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8(out.stdout).unwrap();
        let inventory = text.trim_end().strip_suffix("TM-REMOVED").unwrap();
        let reviewed = parse(inventory).unwrap();
        assert_eq!(
            reviewed.apps[0].revision,
            listing(&ENTRY.replace("Store", "Developer")).apps[0].revision
        );
        assert!(reviewed.apps[0].revision.is_some());
    }
}
