//! Treat the same Flatpak ref in two installations as two independent apps.
use super::{icons::Icons, PathBuf, Report};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, process::Command};
use taskmanager_core::platform::{
    inventory::apps::{Application, PackageSource, Removal},
    parse::packages::flatpak_row,
};

const TOOL: &str = "/usr/bin/flatpak";

fn scope(source: PackageSource) -> Option<&'static str> {
    match source {
        PackageSource::FlatpakUser => Some("--user"),
        PackageSource::FlatpakSystem => Some("--system"),
        _ => None,
    }
}

fn query(args: &[&str]) -> Option<String> {
    let out = Command::new(TOOL)
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn list(source: PackageSource) -> Option<String> {
    query(&[
        "list",
        scope(source)?,
        "--app",
        "--columns=application,arch,branch,version,name",
    ])
}
fn info(source: PackageSource, reference: &str) -> Option<String> {
    query(&[
        "info",
        scope(source)?,
        "--show-ref",
        "--show-commit",
        "--show-size",
        reference,
    ])
}

pub(super) fn attach(
    report: &mut Report,
    roots: &mut Vec<PathBuf>,
    user: Option<&std::path::Path>,
) -> bool {
    if !std::path::Path::new(TOOL).is_file() {
        return false;
    }
    // Use the same installation roots as the CLI. Desktop environments
    // normally include both export directories in XDG_DATA_DIRS.
    let exports = |key: &str, fallback: Option<PathBuf>| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or(fallback)
            .map(|dir| dir.join("exports/share"))
    };
    let installations = [
        (
            PackageSource::FlatpakUser,
            exports("FLATPAK_USER_DIR", user.map(|dir| dir.join("flatpak"))),
        ),
        (
            PackageSource::FlatpakSystem,
            exports(
                "FLATPAK_SYSTEM_DIR",
                Some(PathBuf::from("/var/lib/flatpak")),
            ),
        ),
    ];
    // A shared ID does not imply shared artwork. Search this installation
    // first, then ordinary desktop themes, never the other Flatpak export.
    let themes: Vec<_> = roots
        .iter()
        .filter(|path| {
            !installations
                .iter()
                .any(|(_, dir)| dir.as_ref() == Some(*path))
        })
        .cloned()
        .collect();
    let mut found = false;
    for (source, dir) in installations {
        let Some(text) = list(source) else { continue };
        let search: Vec<_> = dir.iter().chain(&themes).cloned().collect();
        let mut icons = Icons::new(&search);
        let before = report.apps.len();
        let complete = append(report, source, &text, |reference| info(source, reference));
        for app in &mut report.apps[before..] {
            app.icon = icons.get(&app.identifier);
        }
        // A complete application listing supersedes the export directory.
        // Preserve the launcher fallback when the list format is unknown.
        if complete && report.apps.len() > before {
            roots.retain(|path| Some(path) != dir.as_ref());
        }
        found |= report.apps.len() > before;
    }
    found
}

fn append(
    report: &mut Report,
    source: PackageSource,
    text: &str,
    mut details: impl FnMut(&str) -> Option<String>,
) -> bool {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for line in text.lines().filter(|s| !s.is_empty()) {
        let Some(entry) = flatpak_row(line) else {
            return false;
        };
        if !seen.insert(entry.reference.clone()) {
            return false;
        }
        entries.push(entry);
    }
    let label = if source == PackageSource::FlatpakUser {
        "User"
    } else {
        "System"
    };
    for entry in entries {
        let mut app = Application {
            identifier: entry.id.into(),
            package: Some(entry.reference.clone()),
            package_source: source,
            ..Default::default()
        };
        if let Some(reply) = details(&entry.reference) {
            if let Some((commit, size)) = entry.details(&reply) {
                let mut hash = Sha256::new();
                hash.update(label);
                hash.update(&entry.reference);
                hash.update(commit);
                app.size = Some(size);
                app.revision = Some(hash.finalize().into());
            }
        }
        report.rows.push([
            entry.name.into(),
            entry.version.into(),
            label.into(),
            format!("Flatpak · {label} · {}", entry.reference),
        ]);
        report.apps.push(app);
    }
    true
}

#[cfg(target_os = "linux")]
pub(super) fn uninstall(choice: Removal, source: PackageSource) -> Result<Report, String> {
    use std::process::Stdio;
    let flag = scope(source).ok_or("Unknown installation")?;
    let key = choice.row[3].clone();
    remove(
        choice,
        source,
        || list(source),
        |reference| info(source, reference),
        |reference| {
            let result = Command::new(TOOL)
                .args([
                    "uninstall",
                    flag,
                    "--app",
                    "--noninteractive",
                    "--no-related",
                    reference,
                ])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())?;
            if result.status.success() {
                Ok(())
            } else {
                Err("Package removal failed. Refresh the application list.".into())
            }
        },
    )?;
    let mut report = super::local(super::Request::Applications)?;
    if report.rows.iter().any(|row| row[3] == key) {
        return Err("Package removal could not be verified".into());
    }
    report.note = "Uninstalled".into();
    Ok(report)
}

fn remove(
    choice: Removal,
    source: PackageSource,
    mut listing: impl FnMut() -> Option<String>,
    mut details: impl FnMut(&str) -> Option<String>,
    run: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    let stale = "Application changed. Refresh and review again.";
    if !choice.related.is_empty() || scope(source).is_none() {
        return Err(stale.into());
    }
    let mut fresh = Report::default();
    if !append(&mut fresh, source, &listing().ok_or(stale)?, |reference| {
        if choice.row[3].ends_with(reference) {
            details(reference)
        } else {
            None
        }
    }) {
        return Err(stale.into());
    }
    let index = choice.verify(&fresh)?;
    let reference = fresh.apps[index].package.as_deref().ok_or(stale)?;
    run(reference)?;
    let unknown = "Package removal could not be verified";
    let text = listing().ok_or(unknown)?;
    if text
        .lines()
        .any(|line| flatpak_row(line).is_none_or(|a| a.reference == reference))
    {
        return Err(unknown.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const USER: PackageSource = PackageSource::FlatpakUser;
    const SYSTEM: PackageSource = PackageSource::FlatpakSystem;
    const REF: &str = "app/org.example.Editor/x86_64/stable";
    const ROW: &str = "org.example.Editor\tx86_64\tstable\t1.0\tEditor";
    fn reply(hash: &str) -> Option<String> {
        Some(format!("{REF} {} 3210", hash.repeat(64)))
    }
    fn choice() -> Removal {
        let mut report = Report::default();
        assert!(append(&mut report, USER, ROW, |_| reply("a")));
        Removal {
            row: report.rows[0].clone(),
            revision: report.apps[0].revision.unwrap(),
            related: vec![],
        }
    }

    #[test]
    fn scope_and_commit_are_bound_to_the_review() {
        for (source, hash) in [(USER, "b"), (SYSTEM, "a")] {
            assert!(remove(
                choice(),
                source,
                || Some(ROW.into()),
                |_| reply(hash),
                |_| panic!("unexpected removal")
            )
            .is_err());
        }
        assert!(remove(
            choice(),
            USER,
            || Some(ROW.into()),
            |_| reply("a"),
            |_| Ok(())
        )
        .is_err());
        let mut reads = 0;
        remove(
            choice(),
            USER,
            || {
                reads += 1;
                Some(if reads == 1 {
                    ROW.to_string()
                } else {
                    ROW.replace("stable", "beta")
                })
            },
            |_| reply("a"),
            |id| {
                assert_eq!(id, REF);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(reads, 2);
    }
    #[test]
    fn missing_info_is_read_only_and_duplicates_are_rejected() {
        let mut report = Report::default();
        assert!(!append(&mut report, USER, &format!("{ROW}\n{ROW}"), |_| {
            reply("a")
        }));
        assert!(report.rows.is_empty());
        assert!(append(&mut report, USER, ROW, |_| None));
        assert!(report.apps[0].revision.is_none());
        assert_eq!(report.apps[0].size, None);
        assert!(append(&mut report, SYSTEM, ROW, |_| reply("a")));
        assert_ne!(report.rows[0][3], report.rows[1][3]);
        assert_eq!(report.apps[1].size, Some(3210));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod isolated;
