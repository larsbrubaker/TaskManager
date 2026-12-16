//! Reconcile Startup folder entries with Windows' resolved desktop commands.
//! Never open a file or resolve a shortcut. Match within each folder so a
//! shared shortcut cannot suppress a personal entry with the same name.
use super::{Report, StartupSource};
use std::collections::HashMap;
use taskmanager_core::platform::inventory::Row;

fn shared(row: &Row) -> bool {
    row[3].trim().eq_ignore_ascii_case("Common Startup")
}

#[derive(Default)]
struct Directory {
    names: HashMap<String, usize>,
    stems: HashMap<String, Vec<usize>>,
    paths: HashMap<String, usize>,
}

impl Directory {
    fn index(files: &[Row]) -> Self {
        let mut dir = Self::default();
        for (i, file) in files.iter().enumerate() {
            let name = file[0].to_lowercase();
            if let Some((stem, _)) = name.rsplit_once('.') {
                dir.stems.entry(stem.to_owned()).or_default().push(i);
            }
            dir.names.insert(name, i);
            dir.paths.insert(file[2].to_lowercase(), i);
        }
        dir
    }

    // Prefer the registered name over the command. A shortcut can point
    // at a second executable in the same directory.
    fn candidates(&self, entry: &Row) -> Option<(&[usize], bool)> {
        let name = entry[0].to_lowercase();
        if let Some(index) = self.names.get(&name) {
            return Some((std::slice::from_ref(index), true));
        }
        if let Some(indices) = self.stems.get(&name) {
            return Some((indices, true));
        }
        let command = entry[2].trim().trim_matches('"').to_lowercase();
        self.paths
            .get(&command)
            .map(|index| (std::slice::from_ref(index), false))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    Current,
    Other,
    Unknown,
}

pub(super) fn merge(
    report: &mut Report,
    files: Vec<Row>,
    account: Option<&str>,
    command_owners: &[Owner],
) -> bool {
    let sources = report.startup_sources.get_or_insert_with(Vec::new);
    let (common, personal): (Vec<_>, Vec<_>) = files.into_iter().partition(shared);
    let mut complete = true;
    for (shared_scope, files) in [(false, personal), (true, common)] {
        if files.is_empty() {
            continue;
        }
        let dir = Directory::index(&files);
        let mut covered = vec![false; files.len()];
        // A resolved program is not the registration file. Retain the
        // original command and attach only unique name matches. A match on
        // the command alone can be the target of a different shortcut.
        let mut owners = vec![None; files.len()];
        for (i, (row, source)) in report.rows.iter().zip(sources.iter()).enumerate() {
            if *source != StartupSource::Folder || shared(row) != shared_scope {
                continue;
            }
            // Only the current account's personal folder was scanned.
            // Keep other users' commands, but never count them as our files.
            let owner = command_owners[i];
            if !shared_scope && owner == Owner::Other {
                continue;
            }
            // An unrelated display title might represent any file in this
            // folder. Preserve Windows' rows and keep the other scope usable.
            let Some((indices, by_name)) = dir.candidates(row) else {
                complete = false;
                covered.fill(true);
                owners.fill(None);
                break;
            };
            complete &= indices.len() == 1;
            for &index in indices {
                let user = row[1].to_lowercase();
                let personal = user != "—"
                    && (user == files[index][1].to_lowercase()
                        || account.is_some_and(|a| user == a.to_lowercase()));
                owners[index] = (!covered[index]
                    && indices.len() == 1
                    && by_name
                    && (shared_scope || owner == Owner::Current || personal))
                    .then_some(i);
                covered[index] = true;
            }
        }
        for ((file, seen), owner) in files.into_iter().zip(covered).zip(owners) {
            if let Some(i) = owner {
                let [_, _, path, _] = file;
                report.startup_files.insert(i, path);
            } else if !seen {
                report.rows.push(file);
                sources.push(StartupSource::Folder);
            }
        }
    }
    complete
}
