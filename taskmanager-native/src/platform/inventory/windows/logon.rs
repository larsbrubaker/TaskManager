//! Only existing per-account logon tasks have a verified Windows switch.
//! Registry and Startup folder listings keep their source and Settings link.
use super::Report;
use taskmanager_core::platform::inventory::{StartupChange, StartupItem, StartupSource};

const UNAVAILABLE: &str = "Logon tasks unavailable. Other entries use Windows Settings.";
const CHANGED: &str = "Startup entry changed. Refresh and try again.";
const UNCERTAIN: &str = "Could not verify startup change. Refresh to check.";

fn merge(mut report: Report, text: &str) -> Result<Report, String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let partial = match lines.next_back() {
        Some("TM-END") => false,
        Some("TM-PARTIAL") => true,
        _ => return Err(UNAVAILABLE.into()),
    };
    let sources = report.startup_sources.get_or_insert_with(Vec::new);
    if sources.len() != report.rows.len() {
        return Err(UNAVAILABLE.into());
    }
    let mut seen = report
        .rows
        .iter()
        .map(|r| r[3].to_lowercase())
        .collect::<std::collections::HashSet<_>>();
    for line in lines {
        let fields: Vec<_> = line.split('\t').collect();
        let [path, account, command, state, token, ref extra @ ..] = fields[..] else {
            return Err(UNAVAILABLE.into());
        };
        let name = path.rsplit('\\').next().ok_or(UNAVAILABLE)?;
        if !path.starts_with('\\')
            || path[1..].split('\\').any(|c| matches!(c, "" | "." | ".."))
            || path.to_ascii_lowercase().starts_with("\\microsoft\\")
            || account.is_empty()
            || command.is_empty()
            || !seen.insert(path.to_lowercase())
            || !matches!(state, "1" | "0")
        {
            return Err(UNAVAILABLE.into());
        }
        let mut revision = [0; 32];
        let token = if let Some(programs) = token.strip_prefix("programs=") {
            let (count, scope) = programs.split_once(',').ok_or(UNAVAILABLE)?;
            if extra.is_empty()
                || count.parse::<usize>().ok() != Some(extra.len() + 1)
                || extra
                    .iter()
                    .any(|p| p.trim().is_empty() || p.chars().any(char::is_control))
            {
                return Err(UNAVAILABLE.into());
            }
            report.startup_extra_programs.insert(
                report.rows.len(),
                extra.iter().map(|p| (*p).to_owned()).collect(),
            );
            scope
        } else if extra.is_empty() {
            token
        } else {
            return Err(UNAVAILABLE.into());
        };
        let any = token.strip_prefix("any-sign-in=");
        let editable = if let Some(count) = any.or_else(|| token.strip_prefix("triggers=")) {
            let count = count
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 1 || (n == 1 && (any.is_some() || !extra.is_empty())))
                .ok_or(UNAVAILABLE)?;
            if any.is_some() {
                report.startup_any_sign_in.insert(report.rows.len());
            }
            if count > 1 {
                report.startup_triggers.insert(report.rows.len(), count);
            }
            false
        } else {
            if !extra.is_empty()
                || token.len() != 64
                || !token.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(UNAVAILABLE.into());
            }
            for (i, b) in revision.iter_mut().enumerate() {
                *b = u8::from_str_radix(&token[i * 2..i * 2 + 2], 16).map_err(|_| UNAVAILABLE)?;
            }
            true
        };
        report
            .rows
            .push([name.into(), account.into(), command.into(), path.into()]);
        sources.push(StartupSource::LogonTask);
        report.startup.insert(
            path.into(),
            StartupItem {
                enabled: state == "1",
                editable,
                revision,
            },
        );
    }
    if partial {
        report
            .incomplete_startup_sources
            .push(StartupSource::LogonTask);
        report.note = if super::packaged::desktop_incomplete(&report) {
            super::packaged::DESKTOP_PARTIAL
        } else if report.startup_incomplete(StartupSource::PackagedApp) {
            "Some logon tasks and packaged startup entries could not be read."
        } else {
            "Some logon tasks could not be read."
        }
        .into();
    } else if report.startup.values().any(|item| item.editable)
        && report.incomplete_startup_sources.is_empty()
        && !report.startup_incomplete(StartupSource::PackagedApp)
    {
        report.note = "Manage logon tasks here and other entries in Windows Settings.".into();
    }
    Ok(report)
}

fn verified(report: &Report, change: &StartupChange) -> bool {
    let mut rows = report
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row[3].eq_ignore_ascii_case(&change.row[3]));
    let Some((i, row)) = rows.next() else {
        return false;
    };
    rows.next().is_none()
        && row == &change.row
        && report.startup_sources.as_ref().and_then(|s| s.get(i)) == Some(&StartupSource::LogonTask)
}

fn apply(
    change: StartupChange,
    mut read: impl FnMut() -> Result<Report, String>,
    write: impl FnOnce(&StartupChange) -> Result<(), String>,
) -> Result<Report, String> {
    let before = read()?;
    if !verified(&before, &change) || !change.matches(&before) {
        return Err(CHANGED.into());
    }
    write(&change)?;
    let after = read().map_err(|_| UNCERTAIN)?;
    if !verified(&after, &change)
        || !after
            .startup
            .get(&change.row[3])
            .is_some_and(|s| s.editable && s.enabled == change.enabled)
    {
        return Err(UNCERTAIN.into());
    }
    Ok(after)
}

#[cfg(windows)]
fn invoke(change: Option<&StartupChange>) -> Result<String, String> {
    use std::{os::windows::process::CommandExt, process::Command};
    let root = std::env::var_os("SystemRoot").ok_or(UNAVAILABLE)?;
    let system = std::path::PathBuf::from(root).join("System32");
    let mut cmd = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    let action = if let Some(item) = change {
        let token = item
            .revision
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>();
        cmd.env("TM_LOGON_PATH", &item.row[3])
            .env("TM_LOGON_STATE", if item.enabled { "on" } else { "off" })
            .env("TM_LOGON_REVISION", token);
        "Update-ReviewedTask"
    } else {
        "Read-Inventory"
    };
    let script = concat!(
        include_str!("logon/tasks.ps1"),
        "\n",
        include_str!("logon/local.ps1"),
        "\n"
    )
    .to_owned()
        + action;
    let out = cmd
        .current_dir(system)
        .creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|_| UNAVAILABLE)?;
    if !out.status.success() {
        return Err(UNAVAILABLE.into());
    }
    String::from_utf8(out.stdout).map_err(|_| UNAVAILABLE.into())
}

#[cfg(windows)]
pub(super) fn list(desktop: Report) -> Report {
    combine(desktop, invoke(None))
}

fn combine(mut desktop: Report, tasks: Result<String, String>) -> Report {
    match tasks.and_then(|text| merge(desktop.clone(), &text)) {
        Ok(report) => report,
        Err(_) => {
            desktop
                .incomplete_startup_sources
                .push(StartupSource::LogonTask);
            desktop.note = if super::packaged::desktop_incomplete(&desktop) {
                super::packaged::DESKTOP_PARTIAL
            } else if desktop.startup_incomplete(StartupSource::PackagedApp) {
                "Logon tasks unavailable. Some packaged startup entries could not be read."
            } else {
                UNAVAILABLE
            }
            .into();
            desktop
        }
    }
}

#[cfg(windows)]
pub(crate) fn change(item: StartupChange) -> Result<Report, String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.try_lock().map_err(|_| "Startup changes unavailable")?;
    apply(
        item,
        || super::local(super::Request::Startup),
        |change| {
            if invoke(Some(change))
                .is_ok_and(|s| s.trim_start_matches('\u{feff}').trim() == "TM-UPDATED")
            {
                Ok(())
            } else {
                Err(UNCERTAIN.into())
            }
        },
    )
}

#[cfg(test)]
mod tests;
