//! Runtime service changes. Never turn a runtime action into a startup change.
#[cfg(windows)]
use super::scm::invoke;
use super::Report;
#[cfg(not(target_os = "linux"))]
use super::{read, Request};
#[cfg(unix)]
use std::process::Command;
use std::time::Duration;
#[cfg(target_os = "macos")]
use taskmanager_core::platform::inventory::ServiceInfo;
use taskmanager_core::platform::inventory::{same_service, ServiceAction as Action, ServiceChange};

const STALE: &str = "Service changed. Refresh and try again.";
const UNVERIFIED: &str = "Requested state not observed. Check the latest readings.";

#[cfg(target_os = "macos")]
pub(super) fn describe(report: &mut Report) {
    use std::collections::HashMap;
    use taskmanager_core::platform::parse::reports::launch_matches;
    let definitions = super::launch::read();
    let mut agents = HashMap::new();
    for row in &definitions.rows {
        if matches!(row[1].as_str(), "User" | "Login agent" | "System agent") {
            agents.insert(&row[0], row);
        }
    }
    report.services = report
        .rows
        .iter()
        .map(|row| {
            let Some(def) = agents.get(&row[0]) else {
                return ServiceInfo::default();
            };
            let mut info = ServiceInfo {
                description: def[2].clone(),
                revision: None,
            };
            if def[1] == "User" && !row[0].starts_with("application.") {
                if let Some(item) = definitions.startup.get(&def[3]).filter(|s| s.editable) {
                    let target = format!("{}/{}", super::launch::domain(), row[0]);
                    if super::output("/bin/launchctl", &["print", &target])
                        .is_ok_and(|text| launch_matches(&text, &def[3], &row[2]))
                    {
                        info.revision = Some(item.revision);
                    }
                }
            }
            info
        })
        .collect();
}

#[cfg(target_os = "macos")]
fn invoke(change: &ServiceChange) -> Result<(), String> {
    let target = format!("{}/{}", super::launch::domain(), change.row[0]);
    let mut command = Command::new("/bin/launchctl");
    match change.action {
        Action::Start => command.arg("kickstart"),
        Action::Stop => command.args(["kill", "SIGTERM"]),
        Action::Restart => return Err(STALE.into()),
    };
    run(command.arg(target))
}

#[cfg(target_os = "linux")]
fn invoke(change: &ServiceChange) -> Result<(), String> {
    if change.row[3] != "systemd · user" {
        return Err(STALE.into());
    }
    let verb = match change.action {
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Restart => "restart",
    };
    run(Command::new("/usr/bin/systemctl").args([
        "--user",
        "--no-ask-password",
        "--no-block",
        verb,
        "--",
        &format!("{}.service", change.row[0]),
    ]))
}

#[cfg(unix)]
fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} · {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub fn change(change: ServiceChange) -> Result<Report, String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "Service controls unavailable")?;
    #[cfg(target_os = "linux")]
    let snapshot = {
        let name = change.row[0].clone();
        move || super::linux::jobs(Some(&name))
    };
    #[cfg(not(target_os = "linux"))]
    let snapshot = || read(Request::Services);
    execute(
        change,
        snapshot,
        invoke,
        || std::thread::sleep(Duration::from_millis(140)),
        cfg!(any(target_os = "macos", windows)),
    )
}

fn execute(
    mut change: ServiceChange,
    mut snapshot: impl FnMut() -> Result<Report, String>,
    mut invoke: impl FnMut(&ServiceChange) -> Result<(), String>,
    mut pause: impl FnMut(),
    separate_restart: bool,
) -> Result<Report, String> {
    let mut latest = snapshot()?;
    if change.verified_index(&latest).is_none() {
        latest.note = STALE.into();
        return Ok(latest);
    }
    let mut restarting = change.action == Action::Restart && separate_restart;
    if restarting {
        change.action = Action::Stop;
    }
    loop {
        if let Err(message) = invoke(&change) {
            latest = snapshot()?;
            latest.note = message;
            return Ok(latest);
        }
        for _ in 0..12 {
            pause();
            latest = snapshot()?;
            let Some((i, row)) = latest
                .rows
                .iter()
                .enumerate()
                .find(|(_, r)| same_service(r, &change.row))
            else {
                continue;
            };
            let running = row[1] == "Running";
            let replaced = running && row[2] != "—" && row[2] != change.row[2];
            if restarting && replaced {
                return Ok(latest);
            }
            let reached = match change.action {
                Action::Start => running,
                Action::Restart => replaced,
                Action::Stop => matches!(row[1].as_str(), "Stopped" | "Idle"),
            };
            if !reached {
                continue;
            }
            if !restarting {
                return Ok(latest);
            }
            // A manager may relaunch an on-demand agent. Send a start only
            // if it is really idle and still the same verified definition.
            if latest.services.get(i).and_then(|s| s.revision) != Some(change.revision) {
                latest.note = STALE.into();
                return Ok(latest);
            }
            change.row = row.clone();
            change.action = Action::Start;
            if change.verified_index(&latest).is_none() {
                latest.note = STALE.into();
                return Ok(latest);
            }
            break;
        }
        if restarting && change.action == Action::Start {
            restarting = false;
            continue;
        }
        latest.note = UNVERIFIED.into();
        return Ok(latest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::platform::inventory::ServiceInfo;
    fn job(pid: &str) -> Report {
        let state = if pid == "—" { "Idle" } else { "Running" };
        Report {
            rows: vec![["Timer", state, pid, "local"].map(String::from)],
            services: vec![ServiceInfo {
                description: "Timer".into(),
                revision: Some([1; 32]),
            }],
            ..Default::default()
        }
    }
    fn request() -> ServiceChange {
        ServiceChange {
            row: job("10").rows.remove(0),
            action: Action::Restart,
            revision: [1; 32],
        }
    }
    #[test]
    fn stale_duplicate_and_read_only_jobs_cannot_be_controlled() {
        let mut changed = job("10");
        changed.services[0].revision = Some([2; 32]);
        let mut readonly = job("10");
        readonly.services[0].revision = None;
        let mut duplicate = job("10");
        duplicate.rows.push(duplicate.rows[0].clone());
        for report in [
            job("20"),
            job("—"),
            changed,
            readonly,
            duplicate,
            Report::default(),
        ] {
            let out = execute(
                request(),
                || Ok(report.clone()),
                |_| panic!("unexpected command"),
                || {},
                true,
            )
            .unwrap();
            assert_eq!(out.note, STALE);
        }
    }
    #[test]
    fn restart_handles_delayed_stops_automatic_relaunch_and_changed_jobs() {
        let mut changed = job("—");
        changed.services[0].revision = Some([3; 32]);
        for (steps, expected, note) in [
            (
                vec![job("10"), job("10"), job("—"), job("—"), job("45")],
                vec![Action::Stop, Action::Start],
                "",
            ),
            (vec![job("10"), job("12")], vec![Action::Stop], ""),
            (vec![job("10"), changed], vec![Action::Stop], STALE),
        ] {
            let mut steps = steps.into_iter();
            let mut actions = Vec::new();
            let result = execute(
                request(),
                || Ok(steps.next().unwrap()),
                |change| {
                    actions.push(change.action);
                    Ok(())
                },
                || {},
                true,
            )
            .unwrap();
            assert_eq!(result.note, note);
            assert_eq!(actions, expected);
        }
    }
    #[test]
    fn denied_and_unobserved_changes_return_last_actual_reading() {
        for denied in [true, false] {
            let result = execute(
                request(),
                || Ok(job("10")),
                |change| {
                    assert_eq!(change.action, Action::Restart);
                    if denied {
                        Err("Denied".into())
                    } else {
                        Ok(())
                    }
                },
                || {},
                false,
            )
            .unwrap();
            assert_eq!(result.note, if denied { "Denied" } else { UNVERIFIED });
            assert_eq!(result.rows[0][2], "10");
        }
    }
}
