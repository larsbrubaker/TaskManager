//! Only offer removal for a confirmed system package. Never run a desktop
//! entry, modify a launcher directly, purge configuration or remove dependents.
use super::Report;
use sha2::{Digest, Sha256};
use std::{path::Path, process::Command};
use taskmanager_core::platform::{
    inventory::apps::Removal,
    parse::dpkg::{valid_id, Packages},
};

const QUERY: &str = "/usr/bin/dpkg-query";
const DPKG: &str = "/usr/bin/dpkg";
const AUTH: &str = "/usr/bin/pkexec";
const FIELDS: &str = r"-f=${binary:Package}\t${db:Status-Status}\t${Version}\t${Installed-Size}\t${Essential}\t${Protected}\t${Priority}\t${db:Status-Want}\n";

pub(super) fn available() -> bool {
    [DPKG, AUTH].iter().all(|path| Path::new(path).is_file())
}

fn query(args: &[&str]) -> Option<String> {
    let out = Command::new(QUERY)
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin")
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

pub(super) fn inventory() -> Option<(String, String)> {
    Some((
        query(&["-S", "/usr/share/applications/*.desktop"])?,
        query(&["-W", FIELDS])?,
    ))
}

pub(super) fn attach(report: &mut Report, owners: &str, status: &str, enabled: bool) -> bool {
    let packages = Packages::parse(owners, status);
    let mut groups = std::collections::BTreeMap::<&str, Vec<usize>>::new();
    let mut found = false;
    for (i, (row, app)) in report.rows.iter_mut().zip(&mut report.apps).enumerate() {
        let Some(pkg) = packages.owner(&row[3]) else {
            continue;
        };
        app.package = Some(pkg.id.to_owned());
        row[1] = pkg.version.to_owned();
        app.size = pkg.bytes;
        found = true;
        if enabled
            && pkg.removable
            && row[2] == "System"
            && Path::new(&row[3]).parent() == Some(Path::new("/usr/share/applications"))
            && row[3].ends_with(".desktop")
        {
            groups.entry(pkg.id).or_default().push(i);
        }
    }
    // Bind the confirmation to the full set of affected launchers. Directory
    // iteration and the user's sort order do not affect this fingerprint.
    for (pkg, mut members) in groups {
        members.sort_unstable_by_key(|&i| &report.rows[i]);
        let mut hash = Sha256::new();
        hash.update(pkg.as_bytes());
        for &i in &members {
            for field in &report.rows[i] {
                hash.update([0]);
                hash.update(field.as_bytes());
            }
        }
        let revision = hash.finalize().into();
        for i in members {
            report.apps[i].revision = Some(revision);
        }
    }
    found
}

fn remove(
    choice: Removal,
    mut list: impl FnMut() -> Result<Report, String>,
    check: impl FnOnce(&str) -> Result<(), String>,
    run: impl FnOnce(&str) -> Result<i32, String>,
    removed: impl FnOnce(&str) -> bool,
) -> Result<Report, String> {
    let stale = "Application changed. Refresh and review again.";
    if !choice.related.is_empty() {
        return Err(stale.into());
    }
    let resolve = |report: &Report| -> Result<String, String> {
        let index = choice.verify(report)?;
        report.apps[index]
            .package
            .clone()
            .filter(|s| valid_id(s))
            .ok_or_else(|| stale.into())
    };
    let id = resolve(&list()?)?;
    check(&id)?;
    if resolve(&list()?)? != id {
        return Err(stale.into());
    }
    match run(&id)? {
        0 => {}
        126 => return Err("Uninstall cancelled".into()),
        127 => return Err("Package removal was not authorized".into()),
        _ => return Err("Package removal failed. Refresh the application list.".into()),
    }
    let confirmed = removed(&id);
    let mut after =
        list().map_err(|_| "Package manager finished. Refresh the application list.")?;
    after.note = if confirmed && !after.apps.iter().any(|a| a.package.as_deref() == Some(&id)) {
        "Uninstalled"
    } else {
        "Package removal could not be verified"
    }
    .into();
    Ok(after)
}

#[cfg(target_os = "linux")]
// Even a simulation checks for ldconfig and start-stop-daemon.
fn dpkg_command() -> Command {
    let mut command = Command::new(DPKG);
    command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LC_ALL", "C");
    command
}

#[cfg(target_os = "linux")]
fn dry_run(mut command: Command, id: &str) -> Result<(), String> {
    let result = command
        .args(["--no-act", "--remove", id])
        .output()
        .map_err(|e| e.to_string())?;
    if result.status.success() {
        return Ok(());
    }
    // dpkg_command fixes the diagnostic locale. Keep unknown failures generic.
    if String::from_utf8_lossy(&result.stderr)
        .lines()
        .any(|line| line.starts_with("dpkg: dependency problems prevent removal of "))
    {
        return Err("Another installed package depends on this one.".into());
    }
    Err("Package manager declined the removal check".into())
}

#[cfg(target_os = "linux")]
pub(crate) fn uninstall(choice: Removal) -> Result<Report, String> {
    use std::process::Stdio;
    remove(
        choice,
        || super::local(super::Request::Applications),
        |id| dry_run(dpkg_command(), id),
        |id| {
            Command::new(AUTH)
                .current_dir("/")
                .args(["--disable-internal-agent", DPKG, "--remove", id])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())?
                .status
                .code()
                .ok_or_else(|| "Package manager interrupted".into())
        },
        |id| query(&["-W", FIELDS]).is_some_and(|text| removal_confirmed(&text, id)),
    )
}

#[cfg(any(test, target_os = "linux"))]
use taskmanager_core::platform::parse::dpkg::removal_confirmed;

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "studio:amd64";
    fn listing(version: &str, names: &[&str]) -> Report {
        let mut report = Report::default();
        let mut owners = String::new();
        for &name in names {
            let path = format!("/usr/share/applications/{name}.desktop");
            owners.push_str(&format!("{ID}: {path}\n"));
            report
                .rows
                .push([name.into(), "—".into(), "System".into(), path]);
            report.apps.push(Default::default());
        }
        let status = format!("{ID}\tinstalled\t{version}\t123\t\t\toptional\tinstall");
        attach(&mut report, &owners, &status, true);
        report
    }
    fn initial() -> Report {
        listing("1", &["Editor", "Viewer"])
    }
    fn choice() -> Removal {
        let data = initial();
        Removal {
            row: data.rows[0].clone(),
            revision: data.apps[0].revision.unwrap(),
            related: vec![],
        }
    }
    #[test]
    fn checks_dependency_result_and_entire_package_again_before_authorization() {
        for changed in [
            listing("2", &["Editor", "Viewer"]),
            listing("1", &["Editor"]),
            listing("1", &["Editor", "Viewer", "Extra"]),
        ] {
            let mut reads = 0;
            let result = remove(
                choice(),
                || {
                    reads += 1;
                    Ok(if reads == 1 {
                        initial()
                    } else {
                        changed.clone()
                    })
                },
                |_| Ok(()),
                |_| panic!("changed target"),
                |_| false,
            );
            assert!(result.is_err());
            assert_eq!(reads, 2);
        }
        let result = remove(
            choice(),
            || Ok(initial()),
            |_| Err("Required dependency".into()),
            |_| panic!("dependency"),
            |_| false,
        );
        assert_eq!(result.err().as_deref(), Some("Required dependency"));
    }

    #[test]
    fn shared_package_is_removed_once_and_requires_readback() {
        for (exit, verified, expected) in [
            (0, true, "Uninstalled"),
            (0, false, "Package removal could not be verified"),
            (126, false, "Uninstall cancelled"),
            (127, false, "Package removal was not authorized"),
        ] {
            let mut reads = 0;
            let result = remove(
                choice(),
                || {
                    reads += 1;
                    Ok(if reads < 3 {
                        listing("1", &["Viewer", "Editor"])
                    } else {
                        Report::default()
                    })
                },
                |id| {
                    assert_eq!(id, ID);
                    Ok(())
                },
                |id| {
                    assert_eq!(id, ID);
                    Ok(exit)
                },
                |id| {
                    assert_eq!(exit, 0);
                    assert_eq!(id, ID);
                    verified
                },
            );
            assert_eq!(result.map(|r| r.note).unwrap_or_else(|e| e), expected);
            assert_eq!(reads, if exit == 0 { 3 } else { 2 });
        }
        assert!(!removal_confirmed("", ID));
        assert!(!removal_confirmed(
            &format!("{ID}\tinstalled\t1\t123\t\t\toptional\tinstall"),
            ID
        ));
        assert!(!removal_confirmed(
            &format!("{ID}\thalf-installed\t1\t123\t\t\toptional\tinstall"),
            ID
        ));
        assert!(removal_confirmed(
            &format!("{ID}\tconfig-files\t1\t123\t\t\toptional\tinstall"),
            ID
        ));
        assert!(removal_confirmed(
            "other\tinstalled\t1\t123\t\t\toptional\tinstall",
            ID
        ));
    }

    #[test]
    fn read_only_when_tools_or_required_metadata_are_missing() {
        for (enabled, flags) in [
            (false, "\t\toptional\tinstall"),
            (true, "yes\t\toptional\tinstall"),
            (true, "\t\trequired\tinstall"),
            (true, "\t\toptional\thold"),
        ] {
            let mut report = Report {
                rows: initial().rows,
                apps: vec![Default::default(); 2],
                ..Default::default()
            };
            let status = format!("{ID}\tinstalled\t1\t123\t{flags}");
            let owners = format!("{ID}: {}", report.rows[0][3]);
            assert!(attach(&mut report, &owners, &status, enabled));
            assert_eq!(report.apps[0].package.as_deref(), Some(ID));
            assert!(report.apps[0].revision.is_none());
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod isolated;
