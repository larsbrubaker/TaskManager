//! Query owners in batches. Only exact launcher paths can acquire metadata.
use super::{PathBuf, Report};
use taskmanager_core::platform::{
    inventory::apps::{Removal, DEPENDENTS},
    parse::packages::{matches_rpm, rpm_candidate},
};
#[cfg(target_os = "linux")]
mod kit;

use taskmanager_core::platform::{inventory::apps::PackageSource, parse::packages::rpm_owners};

const RPM: &str = "/usr/bin/rpm";
const AUTH: &str = "/usr/bin/pkexec";
pub(super) fn attach(report: &mut Report) -> bool {
    if !std::path::Path::new(RPM).is_file() {
        return false;
    }
    let paths: Vec<_> = report
        .rows
        .iter()
        .zip(&report.apps)
        .filter(|(r, a)| {
            a.package.is_none()
                && PathBuf::from(&r[3]).parent()
                    == Some(std::path::Path::new("/usr/share/applications"))
        })
        .map(|(r, _)| r[3].clone())
        .collect();
    let mut complete = true;
    let mut found = false;
    for batch in paths.chunks(64) {
        let Ok(result) = query_owners(std::process::Command::new(RPM), batch) else {
            complete = false;
            continue;
        };
        // rpm can return nonzero for unowned files alongside valid rows.
        let Ok(text) = String::from_utf8(result.stdout) else {
            complete = false;
            continue;
        };
        found |= apply(report, batch, &text);
    }
    #[cfg(target_os = "linux")]
    let available = || std::path::Path::new(AUTH).is_file() && kit::available();
    #[cfg(not(target_os = "linux"))]
    let available = || false;
    if found && complete && available() {
        bind(report);
    }
    found
}

fn query_owners(
    mut cmd: std::process::Command,
    batch: &[String],
) -> std::io::Result<std::process::Output> {
    // RPM v6 stores 64-bit sizes. Older packages may only carry SIZE.
    const FIELDS: &str = concat!(
        r"%{NAME}\t%|EPOCH?{%{EPOCH}:}:{}|%{VERSION}-%{RELEASE}\t",
        r"%{ARCH}\t%|LONGSIZE?{%{LONGSIZE}}:{%{SIZE}}|\t%{VENDOR}[\t%{FILENAMES}]\n"
    );
    cmd.env("LC_ALL", "C")
        .args(["-qf", "--queryformat", FIELDS, "--"])
        .args(batch)
        .output()
}

fn apply(report: &mut Report, paths: &[String], text: &str) -> bool {
    let owners = rpm_owners(text);
    let mut found = false;
    for (row, app) in report.rows.iter_mut().zip(&mut report.apps) {
        if app.package.is_some() || !paths.contains(&row[3]) {
            continue;
        }
        let Some(pkg) = owners.get(row[3].as_str()) else {
            continue;
        };
        row[1] = pkg.version.to_owned();
        app.package = Some(pkg.name.clone());
        app.package_source = PackageSource::Rpm;
        app.publisher = pkg.vendor.to_owned();
        app.size = pkg.size;
        found = true;
    }
    found
}

#[test]
fn only_requested_paths_receive_rpm_metadata() {
    let a = "/usr/share/applications/edit.desktop".to_string();
    let b = "/usr/share/applications/view.desktop".to_string();
    let mut report = Report {
        rows: [a.clone(), b.clone()]
            .map(|path| ["App".into(), "—".into(), "System".into(), path])
            .to_vec(),
        apps: vec![Default::default(); 2],
        ..Default::default()
    };
    let text = format!("studio\t1.2-3\tx86_64\t2048\tExample\t{a}\t{b}\n");
    assert!(apply(&mut report, &[a], &text));
    assert_eq!(report.apps[0].package.as_deref(), Some("studio.x86_64"));
    assert_eq!(report.apps[0].publisher, "Example");
    assert_eq!(report.apps[0].size, Some(2048));
    assert!(report.apps[0].revision.is_none());
    assert!(report.apps[1].package.is_none());
}

// Repeated rows for one package must describe one installed version.
// Hash the visible membership independent of file enumeration order.
fn bind(report: &mut Report) {
    use sha2::{Digest, Sha256};
    let mut groups = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (i, app) in report.apps.iter().enumerate() {
        if app.package_source == PackageSource::Rpm {
            if let Some(id) = &app.package {
                groups.entry(id.clone()).or_default().push(i);
            }
        }
    }
    for (id, mut indices) in groups {
        indices.sort_unstable_by_key(|&i| &report.rows[i]);
        let version = &report.rows[indices[0]][1];
        let mut seen = std::collections::HashSet::new();
        if !rpm_candidate(&id, version)
            || indices.iter().any(|&i| {
                let r = &report.rows[i];
                &r[1] != version
                    || r[2] != "System"
                    || !seen.insert(&r[3])
                    || r[3].chars().any(char::is_control)
                    || !r[3]
                        .strip_prefix("/usr/share/applications/")
                        .is_some_and(|file| file.ends_with(".desktop") && !file.contains('/'))
            })
        {
            continue;
        }
        let mut hash = Sha256::new();
        hash.update(b"RPM\0");
        hash.update(id.as_bytes());
        for &i in &indices {
            let app = &report.apps[i];
            for field in report.rows[i].iter().chain([&app.publisher]) {
                hash.update([0]);
                hash.update(field.as_bytes());
            }
            hash.update(app.size.unwrap_or_default().to_le_bytes());
        }
        let revision = hash.finalize().into();
        for i in indices {
            report.apps[i].revision = Some(revision);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Request<'a> {
    Resolve(&'a str),
    Simulate(&'a str),
    Remove(&'a str, &'a str),
}
type Events = Vec<(u32, String)>;
const DECLINED: &str = "Package manager declined the removal check";
const STALE: &str = "Application changed. Refresh and review again.";

fn remove(
    choice: Removal,
    mut list: impl FnMut() -> Result<Report, String>,
    mut transaction: impl FnMut(Request<'_>) -> Result<Events, String>,
) -> Result<Report, String> {
    if !choice.related.is_empty() {
        return Err(STALE.into());
    }
    let target = |report: &Report| -> Result<String, String> {
        let i = choice.verify(report)?;
        let app = &report.apps[i];
        app.package
            .clone()
            .filter(|id| {
                app.package_source == PackageSource::Rpm && rpm_candidate(id, &choice.row[1])
            })
            .ok_or_else(|| STALE.into())
    };
    let package = target(&list()?)?;
    let (name, _) = package.rsplit_once('.').ok_or(STALE)?;
    // PackageKit 1.x InfoEnum: installed = 1, removing = 13.
    // PackageKit packs update severity above the info field.
    let mut query = |request: Request<'_>| {
        transaction(request).map(|mut rows| {
            for (info, _) in &mut rows {
                *info &= 0xffff;
            }
            rows
        })
    };
    let resolved = query(Request::Resolve(name))?;
    let [(1, id)] = resolved.as_slice() else {
        return Err(STALE.into());
    };
    if !matches_rpm(&package, &choice.row[1], id) {
        return Err(STALE.into());
    }
    let plan = query(Request::Simulate(id))?;
    if !matches!(plan.as_slice(), [(13, planned)] if matches_rpm(&package,&choice.row[1],planned)) {
        // Only explain a dependent removal when both identities are known.
        let selected = plan
            .iter()
            .any(|(info, id)| *info == 13 && matches_rpm(&package, &choice.row[1], id));
        let additional = plan.iter().any(|(info, id)| {
            let mut parts = id.split(';');
            let (Some(other), Some(version), Some(arch)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return false;
            };
            let other_package = format!("{other}.{arch}");
            *info == 13
                && other != name
                && rpm_candidate(&other_package, version)
                && matches_rpm(&other_package, version, id)
        });
        return Err(if selected && additional {
            DEPENDENTS
        } else {
            DECLINED
        }
        .into());
    }
    if target(&list()?)? != package || query(Request::Resolve(name))? != resolved {
        return Err(STALE.into());
    }
    transaction(Request::Remove(&package, &choice.row[1]))?;
    let confirmed = transaction(Request::Resolve(name)).is_ok_and(|rows| rows.is_empty());
    let mut after =
        list().map_err(|_| "Package manager finished. Refresh the application list.")?;
    after.note = if confirmed
        && !after.apps.iter().any(|app| {
            app.package_source == PackageSource::Rpm && app.package.as_ref() == Some(&package)
        }) {
        "Uninstalled"
    } else {
        "Package removal could not be verified"
    }
    .into();
    Ok(after)
}

#[cfg(target_os = "linux")]
pub(crate) fn uninstall(choice: Removal) -> Result<Report, String> {
    remove(
        choice,
        || super::local(super::Request::Applications),
        |request| match request {
            Request::Remove(package, version) => erase(package, version, |mut cmd| {
                let out = cmd.output().map_err(|e| e.to_string())?;
                Ok((out.status.code(), out.stdout))
            }),
            query => kit::transaction(query),
        },
    )
}

// A label can also be the literal name of another package. Ask RPM to
// resolve it and compare the exact identity on both sides of the dry run.
fn erase_label(package: &str, version: &str) -> Result<(String, String), String> {
    if !rpm_candidate(package, version) {
        return Err(STALE.into());
    }
    let (name, arch) = package.rsplit_once('.').ok_or(STALE)?;
    let (epoch, vr) = version.split_once(':').unwrap_or(("0", version));
    Ok((
        format!("{name}-{vr}.{arch}"),
        format!("{name}\t{epoch}:{vr}\t{arch}\n"),
    ))
}

fn erase(
    package: &str,
    version: &str,
    mut run: impl FnMut(std::process::Command) -> Result<(Option<i32>, Vec<u8>), String>,
) -> Result<Events, String> {
    use std::process::{Command, Stdio};
    let (label, expected) = erase_label(package, version)?;
    let query = [
        "-q",
        "--queryformat",
        r"%{NAME}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\t%{ARCH}\n",
    ];
    for args in [query.as_slice(), &["--erase", "--test"], query.as_slice()] {
        let mut command = Command::new(RPM);
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .current_dir("/")
            .args(args)
            .arg("--")
            .arg(&label);
        let (exit, stdout) = run(command)?;
        if exit != Some(0) {
            return Err(DECLINED.into());
        }
        if args == query && stdout != expected.as_bytes() {
            return Err(STALE.into());
        }
    }
    let mut auth = Command::new(AUTH);
    auth.current_dir("/")
        .args(["--disable-internal-agent", RPM, "--erase", "--", &label])
        .stdin(Stdio::null());
    match run(auth)?.0 {
        Some(0) => Ok(Vec::new()),
        Some(126) => Err("Uninstall cancelled".into()),
        Some(127) => Err("Package removal was not authorized".into()),
        _ => Err("Package removal failed. Refresh the application list.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "studio;3.1-1.fc41;x86_64;installed:updates";

    #[test]
    fn exact_label_requires_a_well_formed_package_and_epoch() {
        assert_eq!(
            erase_label("studio.x86_64", "1:2-3").unwrap(),
            ("studio-2-3.x86_64".into(), "studio\t1:2-3\tx86_64\n".into())
        );
        assert!(erase_label("--allmatches.x86_64", "2-3").is_err());
    }
    #[test]
    fn only_one_exact_erase_can_follow_a_successful_dry_run() {
        for (case, expected) in [
            ("changed", Some(STALE)),
            ("blocked", Some(DECLINED)),
            ("cancel", Some("Uninstall cancelled")),
            ("ok", None),
        ] {
            let mut step = 0;
            let result = erase("studio.x86_64", "3-1", |command| {
                step += 1;
                let args = command
                    .get_args()
                    .map(|v| v.to_str().unwrap())
                    .collect::<Vec<_>>();
                if step == 4 {
                    assert_eq!(command.get_program(), AUTH);
                    assert_eq!(
                        args,
                        [
                            "--disable-internal-agent",
                            RPM,
                            "--erase",
                            "--",
                            "studio-3-1.x86_64"
                        ]
                    );
                    return Ok((Some(if case == "cancel" { 126 } else { 0 }), vec![]));
                }
                assert_eq!(command.get_program(), RPM);
                if step == 2 {
                    assert_eq!(args, ["--erase", "--test", "--", "studio-3-1.x86_64"]);
                    return Ok((Some(i32::from(case == "blocked")), vec![]));
                }
                assert_eq!(args[0], "-q");
                let data = if step == 3 && case == "changed" {
                    b"studio\t1:3-1\tx86_64\n"
                } else {
                    b"studio\t0:3-1\tx86_64\n"
                };
                Ok((Some(0), data.to_vec()))
            });
            assert_eq!(result.err().as_deref(), expected);
            assert_eq!(
                step,
                match case {
                    "blocked" => 2,
                    "changed" => 3,
                    _ => 4,
                }
            );
        }
    }

    fn listing(names: &[&str]) -> Report {
        let mut report = Report::default();
        let mut paths = Vec::new();
        for &name in names {
            let path = format!("/usr/share/applications/{name}.desktop");
            paths.push(path.clone());
            report
                .rows
                .push([name.into(), "—".into(), "System".into(), path]);
            report.apps.push(Default::default());
        }
        let text = format!(
            "studio\t3.1-1.fc41\tx86_64\t2048\tExample\t{}",
            paths.join("\t")
        );
        apply(&mut report, &paths, &text);
        bind(&mut report);
        report
    }
    fn initial() -> Report {
        listing(&["Editor", "Viewer"])
    }
    fn choice() -> Removal {
        let r = initial();
        Removal {
            row: r.rows[0].clone(),
            revision: r.apps[0].revision.unwrap(),
            related: vec![],
        }
    }
    #[test]
    fn stale_or_ambiguous_targets_never_reach_authorization() {
        for fresh in [
            listing(&["Editor"]),
            listing(&["Editor", "Viewer", "Tools"]),
            listing(&["Editor", "Editor"]),
        ] {
            let mut n = 0;
            let result = remove(
                choice(),
                || {
                    n += 1;
                    Ok(if n == 1 { initial() } else { fresh.clone() })
                },
                |op| match op {
                    Request::Resolve("studio") => Ok(vec![(1, ID.into())]),
                    Request::Simulate(ID) => Ok(vec![(13, ID.into())]),
                    _ => panic!("unexpected action {op:?}"),
                },
            );
            assert_eq!(result.err().as_deref(), Some(STALE));
            assert_eq!(n, 2);
        }
        for ids in [
            vec![],
            vec![(1, ID.into()), (1, ID.into())],
            vec![(1, ID.replace("3.1", "3.2"))],
            vec![(2, ID.into())],
        ] {
            assert!(remove(
                choice(),
                || Ok(initial()),
                |op| {
                    assert_eq!(op, Request::Resolve("studio"));
                    Ok(ids.clone())
                }
            )
            .is_err());
        }
    }

    #[test]
    fn explains_confirmed_additional_removals_before_authorization() {
        let result = remove(
            choice(),
            || Ok(initial()),
            |op| match op {
                Request::Resolve("studio") => Ok(vec![(1, ID.into())]),
                Request::Simulate(ID) => Ok(vec![
                    (13 | (2 << 16), "plugin;1.0-1;noarch;installed".into()),
                    (13, ID.into()),
                ]),
                _ => panic!("unexpected action {op:?}"),
            },
        );
        assert_eq!(
            result.err().as_deref(),
            Some("Would also remove other packages")
        );
    }

    #[test]
    fn refuses_missing_changed_or_additional_simulated_actions() {
        for plan in [
            vec![],
            vec![(13, ID.into()), (13, "dependent".into())],
            vec![(13, "other".into())],
            vec![(12, ID.into())],
        ] {
            let result = remove(
                choice(),
                || Ok(initial()),
                |op| match op {
                    Request::Resolve("studio") => Ok(vec![(1, ID.into())]),
                    Request::Simulate(ID) => Ok(plan.clone()),
                    _ => panic!("unexpected action {op:?}"),
                },
            );
            assert_eq!(result.err().as_deref(), Some(DECLINED));
        }
    }

    #[test]
    fn checks_full_identity_again_and_requires_confirmed_absence() {
        for (case, expected) in [
            ("cancel", "Uninstall cancelled"),
            ("changed", STALE),
            ("still installed", "Package removal could not be verified"),
            ("success", "Uninstalled"),
        ] {
            let mut step = 0;
            let mut reads = 0;
            let result = remove(
                choice(),
                || {
                    reads += 1;
                    Ok(if reads == 3 {
                        Report::default()
                    } else {
                        listing(&["Viewer", "Editor"])
                    })
                },
                |op| {
                    step += 1;
                    match (step, op) {
                        (3, Request::Resolve("studio")) if case == "changed" => {
                            Ok(vec![(1, ID.replace("updates", "other"))])
                        }
                        (1 | 3, Request::Resolve("studio")) => Ok(vec![(1, ID.into())]),
                        (2, Request::Simulate(ID)) => Ok(vec![(13 | (7 << 16), ID.into())]),
                        (4, Request::Remove("studio.x86_64", "3.1-1.fc41")) if case == "cancel" => {
                            Err("Uninstall cancelled".into())
                        }
                        (4, Request::Remove("studio.x86_64", "3.1-1.fc41")) => Ok(vec![]),
                        (5, Request::Resolve("studio")) if case == "still installed" => {
                            Ok(vec![(1, ID.into())])
                        }
                        (5, Request::Resolve("studio")) => Ok(vec![]),
                        _ => panic!("unexpected action {op:?}"),
                    }
                },
            );
            assert_eq!(result.map(|r| r.note).unwrap_or_else(|e| e), expected);
            assert_eq!(
                step,
                match case {
                    "cancel" => 4,
                    "changed" => 3,
                    _ => 5,
                }
            );
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod isolated;
