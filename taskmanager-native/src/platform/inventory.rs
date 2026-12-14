//! On-demand inventories run away from both the GUI and the sampling thread.
#[cfg(target_os = "macos")]
pub(super) mod apps;
#[cfg(target_os = "macos")]
pub(super) mod drivers;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(super) mod jobs;
#[cfg(target_os = "macos")]
pub(super) mod launch;
pub(super) mod scan;
#[cfg(windows)]
mod scm;
#[cfg(windows)]
mod sessions;
use scan::downloads as scan;
#[cfg(any(test, target_os = "linux"))]
use std::fs;
#[cfg(any(test, target_os = "linux", windows))]
use std::path::PathBuf;
use taskmanager_core::{
    format::format_bytes,
    platform::inventory::{Report, Request},
};

/// Each table owns the request sender. Closing the page drops it and the
/// reply receiver, allowing this worker to exit even with lookups queued.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(super) fn process_icons() -> Option<taskmanager_core::platform::inventory::apps::ProcessIcons> {
    use std::sync::mpsc::{channel, sync_channel};
    use taskmanager_core::platform::inventory::apps::ProcessIcons;
    let (requests, paths) = sync_channel::<String>(32);
    let (reply, results) = channel();
    std::thread::Builder::new()
        .name("process-icons".into())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            let mut artwork = linux::process_artwork();
            for path in paths {
                #[cfg(target_os = "macos")]
                let icon = path.ends_with(".app").then(|| apps::icon(&path)).flatten();
                #[cfg(windows)]
                let icon = windows::icons::load(&path);
                #[cfg(target_os = "linux")]
                let icon = artwork(&path);
                if reply.send((path, icon)).is_err() {
                    break;
                }
                agg_gui::animation::signal_async_state_change();
            }
        })
        .ok()?;
    Some(ProcessIcons { requests, results })
}

pub fn read(request: Request) -> Result<Report, String> {
    match request {
        #[cfg(windows)]
        Request::Sessions => sessions::read(),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Request::Sessions => {
            let output = std::process::Command::new("/usr/bin/who")
                .env("LC_ALL", "C")
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err("Login records unavailable".into());
            }
            let text = String::from_utf8_lossy(&output.stdout);
            let rows = text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(taskmanager_core::platform::parse::reports::login)
                .collect::<Option<Vec<_>>>()
                .ok_or("Unrecognized login records")?;
            Ok(Report {
                rows,
                note: "Login records visible to this account · who".into(),
                ..Default::default()
            })
        }
        Request::Volumes => {
            let mut report = Report {
                note: "Mounted volumes · shared containers may report the same space".into(),
                ..Report::default()
            };
            for d in &sysinfo::Disks::new_with_refreshed_list() {
                let path = d.mount_point().display().to_string();
                let total = d.total_space();
                let free = d.available_space();
                let used = total.saturating_sub(free);
                report.capacity.insert(path.clone(), (used, total));
                report.rows.push([
                    d.name().to_string_lossy().into_owned(),
                    format_bytes(used),
                    format_bytes(free),
                    path,
                ]);
            }
            Ok(report)
        }
        Request::Downloads => scan(dirs::download_dir().ok_or("Downloads folder unavailable")?),
        Request::Drivers | Request::Connections => {
            let mut report = local(request)?;
            report.updated_utc = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|t| t.as_secs());
            Ok(report)
        }
        _ => local(request),
    }
}

#[cfg(any(test, target_os = "macos", target_os = "linux", windows))]
fn output(command: &str, args: &[&str]) -> Result<String, String> {
    let mut child = std::process::Command::new(command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        child.creation_flags(0x08000000);
    }
    let out = child
        .args(args)
        .output()
        .map_err(|e| format!("{command} · {e}"))?;
    if !out.status.success() && out.stdout.is_empty() {
        return Err(format!(
            "{command} · {} · {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "macos")]
fn local(request: Request) -> Result<Report, String> {
    use taskmanager_core::platform::parse::reports;
    use Request::*;
    let mut report = Report::default();
    let (text, parse, note): (
        _,
        fn(&str) -> Option<taskmanager_core::platform::inventory::Row>,
        _,
    ) = match request {
        Services => (
            output("/bin/launchctl", &["list"])?,
            reports::launchctl,
            "Jobs visible to the current launchd session",
        ),
        Drivers => return drivers::read(),
        Connections => {
            let listing = output("/usr/sbin/lsof", &["-nP", "-i", "-U", "-FpcLftPnT"])?;
            let sockets = taskmanager_core::platform::inventory::sockets::mac_report(&listing);
            if sockets.rows.is_empty() && !listing.trim().is_empty() {
                return Err("Could not interpret the system listing".into());
            }
            return Ok(sockets);
        }
        Startup => return Ok(launch::read()),
        Applications => return apps::read(),
        _ => return Err("Unsupported listing".into()),
    };
    report.rows = text.lines().filter_map(parse).collect();
    if report.rows.is_empty() && !text.trim().is_empty() {
        return Err("Could not interpret the system listing".into());
    }
    if request == Services {
        jobs::describe(&mut report);
    }
    report.note = note.into();
    Ok(report)
}

#[cfg(any(test, target_os = "linux"))]
pub(super) mod linux;
#[cfg(any(test, target_os = "linux"))]
pub(super) mod xdg;
#[cfg(target_os = "linux")]
use linux::local;
#[cfg(any(test, windows))]
pub(super) mod windows;
#[cfg(windows)]
use windows::local;
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn local(_: Request) -> Result<Report, String> {
    Err("This inventory is unavailable on this operating system".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_reports_bypass_os_queries() {
        for req in [Request::Volumes, Request::Downloads] {
            assert!(linux::local(req).is_err());
            assert!(windows::local(req).is_err());
        }
    }
    #[test]
    fn scan_sorts_largest_first_and_skips_links() {
        let root = std::env::temp_dir().join(format!("taskmanager-scan-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("small.txt"), b"a").unwrap();
        fs::write(root.join("large.txt"), b"hello").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
        let report = scan(root.clone()).unwrap();
        fs::remove_dir_all(root).unwrap();
        assert_eq!(report.rows.len(), 2);
        assert_eq!(report.rows[0][0], "large.txt");
    }

    // Real inventory access is opt-in. Print counts only, never paths or endpoints.
    #[cfg(target_os = "macos")]
    #[test]
    fn local_reports() {
        if std::env::var_os("TASKMANAGER_CHECK_REPORTS").is_none() {
            return;
        }
        use Request::*;
        for req in [
            Sessions,
            Startup,
            Services,
            Applications,
            Volumes,
            Drivers,
            Connections,
        ] {
            let report = read(req).unwrap_or_else(|e| panic!("{req:?}: {e}"));
            if req == Connections {
                assert_eq!(report.rows.len(), report.sockets.len());
                let inet = report.rows.iter().filter(|r| r[1] != "UNIX").count();
                let owners = report.sockets.iter().filter(|s| !s.user.is_empty()).count();
                let states = report
                    .rows
                    .iter()
                    .filter(|r| r[1] == "TCP" && r[2] != "—")
                    .count();
                println!("Internet sockets {inet}, names {owners}, TCP states {states}");
                assert!(inet > 0 && owners > 0);
            }
            if req == Drivers {
                assert_eq!(report.rows.len(), report.drivers.len());
                let wired = report.drivers.iter().filter(|d| d.wired.is_some()).count();
                let paths = report.drivers.iter().filter(|d| d.path.is_some()).count();
                println!("Drivers with wired values {wired}, local bundles {paths}");
                assert!(wired > 0);
                let modules = report
                    .drivers
                    .iter()
                    .filter_map(|d| d.module.as_ref())
                    .collect::<Vec<_>>();
                assert_eq!(
                    modules.len(),
                    report.rows.iter().filter(|r| r[1] == "Loaded").count()
                );
                let linked = modules
                    .iter()
                    .filter(|m| m.linked.as_ref().is_some_and(|l| !l.is_empty()))
                    .count();
                let sized = modules.iter().filter(|m| m.image_size.is_some()).count();
                println!("Modules with links {linked}, sizes {sized}");
                assert!(linked > 0 && sized > 0);
                assert!(report.updated_utc.is_some());
                assert_eq!(paths, report.drivers.iter().filter(|d| d.extension).count());
                if let Some((row, path)) = report
                    .rows
                    .iter()
                    .zip(&report.drivers)
                    .find_map(|(row, info)| Some((row, info.path.as_deref()?)))
                {
                    assert!(drivers::verified(&row[3], path).is_some());
                    assert!(drivers::verified("unrelated.fixture.id", path).is_none());
                }
            }
            if req == Applications {
                assert!(!report.rows.is_empty());
                assert_eq!(report.rows.len(), report.apps.len());
                let with_size = report.apps.iter().filter(|app| app.size.is_some()).count();
                let with_dates = report
                    .apps
                    .iter()
                    .filter(|app| app.modified.is_some())
                    .count();
                let with_versions = report.rows.iter().filter(|r| r[1] != "—").count();
                let icons = report.apps.iter().filter(|app| app.icon.is_some()).count();
                assert!(icons > 0);
                println!("Apps with icons {icons}, sizes {with_size}, modified dates {with_dates}, versions {with_versions}");
                assert!(with_dates > 0 && with_versions > 0);
                for (app, row) in report.apps.iter().zip(&report.rows) {
                    if row[3].starts_with("/System/") {
                        assert!(app.revision.is_none());
                    }
                }
            }
            if req == Services {
                assert_eq!(report.rows.len(), report.services.len());
                let described = report
                    .services
                    .iter()
                    .filter(|s| !s.description.is_empty() && s.description != "—")
                    .count();
                println!("Service descriptions available for {described} jobs");
                assert!(described > 0);
            }
            if req == Startup {
                println!(
                    "Startup settings available for {} rows",
                    report.startup.len()
                );
                assert!(!report.startup.is_empty());
                assert!(report
                    .rows
                    .iter()
                    .filter(|r| r[1].starts_with("System") || r[1] == "Daemon")
                    .all(|r| report.startup.get(&r[3]).is_none_or(|s| !s.editable)));
            }
            println!("{req:?}: {} rows", report.rows.len());
        }
    }
}
