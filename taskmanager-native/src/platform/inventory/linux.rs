//! Read visible Linux desktop launchers, systemd jobs, sockets and kernel modules.
mod deb;
mod flatpak;
mod icons;
mod rpm;
#[cfg(all(test, target_os = "linux"))]
mod service_check;
use super::*;
use taskmanager_core::platform::parse::{desktop::parse_desktop_entry, reports};
pub(super) fn local(request: Request) -> Result<Report, String> {
    use Request::*;
    let mut report = Report::default();
    report.note = match request {
        Services => return jobs(None),
        Connections => {
            let path = ["/usr/bin/ss", "/usr/sbin/ss", "/sbin/ss"]
                .into_iter()
                .find(|p| std::path::Path::new(p).exists())
                .ok_or("Socket listing needs ss from iproute2")?;
            report.rows = output(path, &["-H", "-a", "-t", "-u", "-x", "-n", "-p"])?
                .lines()
                .filter_map(reports::linux_socket)
                .collect();
            "Visible sockets · owners may be hidden"
        }
        Drivers => {
            for line in fs::read_to_string("/proc/modules")
                .map_err(|e| e.to_string())?
                .lines()
            {
                let Some(id) = line.split_whitespace().next() else {
                    continue;
                };
                let path = PathBuf::from("/sys/module").join(id);
                let version = fs::read_to_string(path.join("version"))
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_else(|_| "—".into());
                report.rows.push([
                    id.into(),
                    "Loaded".into(),
                    version,
                    path.display().to_string(),
                ]);
            }
            "Loaded kernel modules"
        }
        Startup => return super::xdg::read(),
        Applications => {
            let (user, mut roots) = data_roots();
            let has_flatpak = flatpak::attach(&mut report, &mut roots, user.as_deref());
            launchers(&roots, user.as_deref(), &mut report);
            let has_deb = packages(&mut report);
            let has_rpm = rpm::attach(&mut report);
            if has_deb || has_rpm || has_flatpak {
                "Desktop launchers · sizes are for whole packages"
            } else {
                "Desktop definitions in standard locations"
            }
        }
        _ => return Err("Unsupported listing".into()),
    }
    .into();
    Ok(report)
}

#[cfg(target_os = "linux")]
pub(crate) fn uninstall(
    choice: taskmanager_core::platform::inventory::apps::Removal,
) -> Result<Report, String> {
    use taskmanager_core::platform::inventory::apps::PackageSource;
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.try_lock().map_err(|_| "Uninstall unavailable")?;
    let fresh = local(Request::Applications)?;
    let index = choice.verify(&fresh)?;
    match fresh.apps[index].package_source {
        PackageSource::Debian => deb::uninstall(choice),
        PackageSource::Rpm => rpm::uninstall(choice),
        PackageSource::Msix => Err("Uninstall unavailable".into()),
        source => flatpak::uninstall(choice, source),
    }
}

pub(in crate::platform) fn data_roots() -> (Option<PathBuf>, Vec<PathBuf>) {
    let user = dirs::data_dir();
    let data = std::env::var_os("XDG_DATA_DIRS")
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut roots = Vec::new();
    for dir in user.iter().cloned().chain(std::env::split_paths(&data)) {
        if dir.is_absolute() && !roots.contains(&dir) {
            roots.push(dir);
        }
    }
    (user, roots)
}

#[cfg(target_os = "linux")]
pub(super) fn process_artwork(
) -> impl FnMut(&str) -> Option<taskmanager_core::platform::inventory::apps::AppIcon> {
    use taskmanager_core::platform::parse::desktop::{launcher_programs, program_file_name};
    let mut names = std::collections::HashMap::new();
    for entry in super::super::linux::desktop_entries() {
        if let Some(id) = &entry.icon {
            for program in launcher_programs([&entry]) {
                names.insert(program, id.clone());
            }
        }
    }
    let mut icons = icons::Icons::new(&data_roots().1);
    move |path| icons.get(names.get(&program_file_name(path)?)?)
}

fn launchers(roots: &[PathBuf], user: Option<&std::path::Path>, report: &mut Report) {
    let mut icons = icons::Icons::new(roots);
    for dir in roots {
        let source = if Some(dir.as_path()) == user {
            "User"
        } else if dir.starts_with("/usr/local") {
            "Local"
        } else {
            "System"
        };
        let root = dir.join("applications");
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(entry) = parse_desktop_entry(&text) else {
                continue;
            };
            if !entry.is_launcher() {
                continue;
            }
            let name = entry
                .name
                .as_deref()
                .unwrap_or_else(|| path.file_stem().and_then(|s| s.to_str()).unwrap_or("—"));
            let location = path.display().to_string();
            report
                .apps
                .push(taskmanager_core::platform::inventory::apps::Application {
                    icon: entry.icon.as_deref().and_then(|id| icons.get(id)),
                    identifier: path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    ..Default::default()
                });
            report
                .rows
                .push([name.into(), "—".into(), source.into(), location]);
        }
    }
}

pub(in crate::platform) fn jobs(target: Option<&str>) -> Result<Report, String> {
    const FIELDS: &str = concat!(
        "--property=Id,Description,MainPID,LoadState,SubState,InvocationID,CanStart,CanStop,",
        "RefuseManualStart,RefuseManualStop,FragmentPath,NeedDaemonReload"
    );
    read_jobs(target, |scope, pattern| {
        output(
            "/usr/bin/systemctl",
            &[scope, "--no-pager", "--all", "show", FIELDS, "--", pattern],
        )
    })
}

fn append_job(report: &mut Report, unit: reports::Unit<'_>, block: &str) {
    use sha2::{Digest, Sha256};
    use taskmanager_core::platform::inventory::ServiceInfo;
    report.rows.push(unit.row);
    report.services.push(ServiceInfo {
        description: unit.description.into(),
        revision: unit
            .controllable
            .then(|| Sha256::digest(block.trim()).into()),
    });
}

fn read_jobs(
    target: Option<&str>,
    mut query: impl FnMut(&str, &str) -> Result<String, String>,
) -> Result<Report, String> {
    let mut report = Report::default();
    let mut sources = Vec::new();
    for user in [true, false] {
        let scope = if user { "--user" } else { "--system" };
        let Ok(text) = query(scope, "*.service") else {
            continue;
        };
        // An empty manager (or one with only missing dependencies)
        // is still available. Preserve fallback for malformed output.
        let mut listed = text.trim().is_empty();
        for block in text.split("\n\n") {
            let Some(unit) = reports::service_unit(block, user) else {
                listed |= block.lines().any(|line| line == "LoadState=not-found");
                continue;
            };
            listed = true;
            append_job(&mut report, unit, block);
        }
        // The wildcard covers loaded units only. A stopped service may
        // already have been collected before the first post-command poll.
        if let Some(name) = target.filter(|name| {
            user && listed
                && reports::service_name(name)
                && !report.rows.iter().any(|row| row[0] == *name)
        }) {
            if let Ok(block) = query(scope, &format!("{name}.service")) {
                if let Some(unit) =
                    reports::service_unit(&block, true).filter(|unit| unit.row[0] == name)
                {
                    append_job(&mut report, unit, &block);
                }
            }
        }
        if listed {
            sources.push(scope);
        }
    }
    report.note = match sources.as_slice() {
        [] => {
            let text = output(
                "/usr/bin/systemctl",
                &[
                    "list-units",
                    "--all",
                    "--type=service",
                    "--plain",
                    "--no-legend",
                    "--no-pager",
                ],
            )?;
            report.rows = text.lines().filter_map(reports::systemd).collect();
            "System service units · substate"
        }
        ["--user"] => "User services · System listing unavailable",
        ["--system"] => "System services · User listing unavailable",
        _ => "User and system services · Controls apply to user jobs",
    }
    .into();
    Ok(report)
}

fn packages(report: &mut Report) -> bool {
    let Some((owners, status)) = deb::inventory() else {
        return false;
    };
    attach_packages(report, &owners, &status)
}

fn attach_packages(report: &mut Report, owners: &str, sizes: &str) -> bool {
    deb::attach(report, owners, sizes, deb::available())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stopped_user_job_can_be_rechecked_after_unloading() {
        let idle = "Id=timer.service\nDescription=Timer\nLoadState=loaded\nMainPID=0\nSubState=dead\nCanStart=yes\nCanStop=yes\nNeedDaemonReload=no\nRefuseManualStart=no\nRefuseManualStop=no\nFragmentPath=/run/user/1000/timer.service";
        let mut exact = 0;
        let report = read_jobs(Some("timer"), |scope, pattern| {
            Ok(match (scope, pattern) {
                ("--user", "*.service") => String::new(),
                ("--user", "timer.service") => {
                    exact += 1;
                    idle.into()
                }
                ("--system", "*.service") => idle.into(),
                _ => panic!("unexpected query"),
            })
        })
        .unwrap();
        assert_eq!(exact, 1);
        for pattern in ["*", "timer?", "--help", "a/b", ""] {
            let blank = read_jobs(Some(pattern), |_, arg| {
                assert_eq!(arg, "*.service");
                Ok(String::new())
            })
            .unwrap();
            assert!(blank.rows.is_empty());
        }
        assert_eq!(report.rows.len(), 2);
        assert_eq!(report.rows[0], ["timer", "Stopped", "—", "systemd · user"]);
        assert!(report.services[0].revision.is_some());
        assert!(report.services[1].revision.is_none());

        for absent in [
            idle.replace("loaded", "not-found"),
            idle.replace("timer", "other"),
        ] {
            let report = read_jobs(Some("timer"), |_, pattern| {
                Ok(if pattern == "*.service" {
                    String::new()
                } else {
                    absent.clone()
                })
            })
            .unwrap();
            assert!(report.rows.is_empty() && report.services.is_empty());
        }
        let report = read_jobs(Some("timer"), |_, pattern| {
            assert_eq!(pattern, "*.service");
            Ok(idle.into())
        })
        .unwrap();
        assert_eq!(report.rows.len(), 2);
    }

    /// Read-only comparison with a running service on a systemd test host.
    #[test]
    fn system_listing_matches_service_manager_and_is_read_only() {
        if std::env::var_os("TASKMANAGER_CHECK_SYSTEMD").is_none() {
            return;
        }
        let report = jobs(None).unwrap();
        assert_eq!(report.rows.len(), report.services.len());
        let mut count = 0;
        for (row, info) in report.rows.iter().zip(&report.services) {
            if row[3] != "systemd" {
                continue;
            }
            count += 1;
            assert!(info.revision.is_none(), "{row:?}");
        }
        let i = report
            .rows
            .iter()
            .position(|row| row[3] == "systemd" && row[0] == "systemd-journald")
            .unwrap();
        let journal = &report.rows[i];
        let field = |key: &str| {
            output(
                "/usr/bin/systemctl",
                &[
                    "--system",
                    "show",
                    "--value",
                    "--property",
                    key,
                    "systemd-journald.service",
                ],
            )
            .unwrap()
            .trim()
            .to_owned()
        };
        assert_eq!(journal[1], "Running");
        assert_eq!(journal[2], field("MainPID"));
        assert_eq!(report.services[i].description, field("Description"));
        eprintln!("{count} read-only system jobs, journal PID {}", journal[2]);
        let user = output(
            "/usr/bin/systemctl",
            &[
                "--user",
                "show",
                "--value",
                "--property",
                "LoadState",
                "systemd-remount-fs.service",
            ],
        );
        if user.is_ok_and(|s| s.trim() == "not-found") {
            assert!(!report
                .rows
                .iter()
                .any(|r| r[0] == "systemd-remount-fs" && r[3] == "systemd · user"));
        }
    }

    #[test]
    fn launcher_uses_main_group_icon_and_preserves_missing_rows() {
        let root = tempfile::tempdir().unwrap();
        let launch = root.path().join("applications");
        let art = root.path().join("pixmaps");
        fs::create_dir_all(&launch).unwrap();
        fs::create_dir_all(&art).unwrap();
        fs::write(art.join("primary.svg"),r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><circle cx="10" cy="10" r="8"/></svg>"#).unwrap();
        for (id, icon) in [("Studio", "primary"), ("Reader", "absent")] {
            fs::write(launch.join(format!("{id}.desktop")),format!("[Desktop Entry]\nType=Application\nName={id}\nIcon={icon}\n[Desktop Action New]\nIcon=secondary")).unwrap();
        }
        let mut report = Report::default();
        launchers(&[root.path().into()], Some(root.path()), &mut report);
        assert_eq!(report.apps.len(), 2);
        for (row, item) in report.rows.iter().zip(&report.apps) {
            assert_eq!(row[2], "User");
            assert_eq!(row[0], item.identifier);
            assert_eq!(item.icon.is_some(), row[0] == "Studio");
        }
    }

    #[test]
    fn package_info_requires_exact_unambiguous_ownership_and_installed_status() {
        let paths = [
            "/system/a.desktop",
            "/system/b.desktop",
            "/system/c.desktop",
            "/user/a.desktop",
        ];
        let mut report = Report {
            rows: paths
                .map(|path| [String::new(), "—".into(), "System".into(), path.into()])
                .to_vec(),
            apps: vec![Default::default(); 4],
            ..Default::default()
        };
        assert!(attach_packages(&mut report,
            "studio:amd64: /system/a.desktop\nstudio:amd64: /system/b.desktop\nother: /system/b.desktop\nold: /system/c.desktop",
            "studio:amd64\tinstalled\t2.1\t125\nold\tconfig-files\t2.0\t300"));
        assert_eq!(report.rows[0][1], "2.1");
        assert_eq!(report.apps[0].size, Some(128000));
        assert_eq!(report.apps[0].package.as_deref(), Some("studio:amd64"));
        assert!(report.apps[1..]
            .iter()
            .all(|a| a.package.is_none() && a.size.is_none()));
    }
}
