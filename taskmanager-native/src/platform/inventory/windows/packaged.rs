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
    let mut owners = Vec::new();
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
            Some(line) if line.trim().is_empty() => continue,
            Some(line) => {
                // Only the optional fifth column conveys ownership. User
                // names, commands and paths can contain the same words.
                let (line, owner) = match line.rsplit_once('\t') {
                    Some((row, scope)) if row.matches('\t').count() == 3 => {
                        let owner = match scope {
                            "current" => folders::Owner::Current,
                            "other" => folders::Owner::Other,
                            _ => return Err("Unrecognized Windows startup listing".into()),
                        };
                        (row, owner)
                    }
                    _ => (line, folders::Owner::Unknown),
                };
                owners.push(owner);
                desktop.push_str(line);
                desktop.push('\n');
            }
            None => return Err("Unrecognized Windows startup listing".into()),
        }
    }
    let mut report = windows_startup(&desktop)?;
    let scanned = !folder_partial && !desktop_partial;
    folder_partial |= !folders::merge(&mut report, files, account, &owners);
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
            report.rows.push(row);
            sources.push(StartupSource::PackagedApp);
        }
    }
    // Add only as much identity as needed. Task IDs can recur in
    // different applications, and application IDs in different packages.
    for part in 0..3 {
        let mut names = std::collections::HashMap::new();

        for row in &report.rows[first..] {
            let name = row[0].to_lowercase();
            let family = row[3].split_once('!').unwrap().0.to_lowercase();
            let (count, first_family, mixed) =
                names.entry(name).or_insert((0, family.clone(), false));
            *count += 1;
            *mixed |= *first_family != family;
        }
        for [title, _, _, id] in &mut report.rows[first..] {
            let (count, _, mixed) = &names[&title.to_lowercase()];
            if *count < 2 {
                continue;
            }
            let (key, task) = id.split_once(" · ").unwrap();
            let (family, app) = key.split_once('!').unwrap();
            let suffix = match part {
                0 => task,
                1 if *mixed => family,
                _ => app,
            };
            title.push_str(" · ");
            title.push_str(suffix);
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

#[cfg(test)]
mod owners;
