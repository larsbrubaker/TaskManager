//! Current-user manifest declarations supplement the desktop listing. They
//! have no switch state or revision and can never be sent to Task Scheduler.
use super::{windows_row, Report};
mod folders;
use taskmanager_core::platform::{inventory::StartupSource, parse::reports::windows_startup};

pub(super) const PARTIAL: &str = "Some packaged startup entries could not be read.";

pub(super) const DESKTOP_PARTIAL: &str = "Desktop startup list incomplete. Refresh to retry.";

pub(super) fn desktop_incomplete(report: &Report) -> bool {
    report.startup_incomplete(StartupSource::Registry)
        || report.startup_incomplete(StartupSource::Folder)
        || report.startup_incomplete(StartupSource::Other)
}

pub(super) fn parse(text: &str) -> Result<Report, String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    let mut desktop = String::new();
    let mut files = Vec::new();
    let mut listing_files = false;
    let mut account = None;
    let mut desktop_partial = false;
    let mut registry_partial = false;
    let mut folder_partial = false;
    loop {
        match lines.next() {
            Some("TM-PACKAGES") => break,
            Some("TM-FOLDER-PARTIAL") => folder_partial = true,
            Some("TM-REGISTRY-PARTIAL") => registry_partial = true,
            Some("TM-DESKTOP-PARTIAL") => desktop_partial = true,
            Some("TM-FILES") => listing_files = true,
            Some(line) if listing_files => {
                if let Some(user) = line
                    .strip_prefix("TM-ACCOUNT\t")
                    .filter(|s| !s.contains('\t'))
                {
                    account = Some(user);
                } else if let Some(file) = windows_row(line) {
                    files.push(file);
                } else {
                    folder_partial = true;
                }
            }
            Some(line) => {
                desktop.push_str(line);
                desktop.push('\n');
            }
            None => return Err("Unrecognized Windows startup listing".into()),
        }
    }
    let mut report = windows_startup(&desktop)?;
    let scanned = !folder_partial && !desktop_partial;
    folder_partial |= !folders::merge(&mut report, files, account);
    // An interrupted listing may omit another file with the same stem or
    // another command referring to this file. Keep the rows without a link.
    if !scanned {
        report.startup_files.clear();
    }
    for (source, incomplete) in [
        (StartupSource::Registry, desktop_partial || registry_partial),
        (StartupSource::Folder, desktop_partial || folder_partial),
        (StartupSource::Other, desktop_partial),
    ] {
        if incomplete {
            report.incomplete_startup_sources.push(source);
        }
    }
    if desktop_incomplete(&report) {
        report.note = DESKTOP_PARTIAL.into();
    }
    let mut partial = match lines.next_back() {
        Some("TM-END") => false,
        Some("TM-PARTIAL") => true,
        _ => {
            report
                .incomplete_startup_sources
                .push(StartupSource::PackagedApp);
            if !desktop_incomplete(&report) {
                report.note = PARTIAL.into();
            }
            return Ok(report);
        }
    };
    let first = report.rows.len();
    let mut seen = std::collections::HashSet::new();
    let mut names = std::collections::HashMap::new();
    let sources = report.startup_sources.get_or_insert_with(Vec::new);
    for line in lines {
        let Some(row) = windows_row(line) else {
            partial = true;
            continue;
        };
        let valid = row[3].split_once(" · ").is_some_and(|(key, task)| {
            !task.trim().is_empty()
                && key.split_once('!').is_some_and(|(family, app)| {
                    !family.is_empty() && !family.contains('\\') && !app.is_empty()
                })
        });
        if !valid || row[0] == "—" {
            partial = true;
            continue;
        }
        if seen.insert(row[3].to_lowercase()) {
            *names.entry(row[0].to_lowercase()).or_insert(0usize) += 1;
            report.rows.push(row);
            sources.push(StartupSource::PackagedApp);
        }
    }
    // A single Start title may cover several independent task declarations.
    // Qualify every duplicate, regardless of manifest enumeration order.
    for row in &mut report.rows[first..] {
        if names[&row[0].to_lowercase()] > 1 {
            if let Some((_, task)) = row[3].split_once(" · ") {
                row[0] = format!("{} · {task}", row[0]);
            }
        }
    }
    if partial {
        report
            .incomplete_startup_sources
            .push(StartupSource::PackagedApp);
        if !desktop_incomplete(&report) {
            report.note = PARTIAL.into();
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests;
