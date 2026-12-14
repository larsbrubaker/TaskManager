//! Per-user XDG startup preferences. Resolve the highest-priority definition
//! by filename. Never write to a system directory or run an Exec command.
use super::Report;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use taskmanager_core::platform::{
    inventory::{StartupChange, StartupItem},
    parse::desktop::{autostart, masks_autostart},
};

const MASK: &str = "[Desktop Entry]\n# TaskManager XDG startup override\nHidden=true\n";
const STALE: &str = "Startup entry changed. Refresh and try again.";
const VERIFY: &str = "Could not verify startup change. Refresh to check.";

struct Roots {
    user: PathBuf,
    system: Vec<PathBuf>,
}

impl Roots {
    fn current() -> Result<Self, String> {
        let user = dirs::config_dir()
            .filter(|p| p.is_absolute())
            .ok_or("Configuration directory unavailable")?
            .join("autostart");
        let dirs = std::env::var_os("XDG_CONFIG_DIRS")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/etc/xdg".into());
        let system = std::env::split_paths(&dirs)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("autostart"))
            .filter(|p| p != &user)
            .collect();
        Ok(Self { user, system })
    }

    fn read(&self) -> Result<Report, String> {
        let mut report = Report {
            note: "Startup preferences · Desktop conditions still apply".into(),
            ..Default::default()
        };
        let mut paths = BTreeMap::new();
        for root in std::iter::once(&self.user).chain(&self.system) {
            let entries = match fs::read_dir(root) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.to_string()),
            };
            for entry in entries {
                let entry = entry.map_err(|e| e.to_string())?;
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "desktop") {
                    paths
                        .entry(entry.file_name())
                        .or_insert_with(Vec::new)
                        .push(path);
                }
            }
        }
        for (name, paths) in paths {
            let first = &paths[0];
            let user = first.parent() == Some(&self.user);
            let content = read_text(first).ok();
            // A mask created here is reversible without freezing a copy of a
            // system command. Show the underlying entry even while masked.
            let masked = user && content.as_deref() == Some(MASK);
            let (path, content) = if masked && paths.len() > 1 {
                (&paths[1], read_text(&paths[1]).ok())
            } else {
                (first, content)
            };
            let Some(location) = path.to_str() else {
                continue;
            };
            let source = if path.parent() == Some(&self.user) {
                "User"
            } else {
                "System"
            };
            let Some((text, entry)) = content
                .as_deref()
                .and_then(|s| autostart(s).map(|a| (s, a)))
            else {
                if content.as_deref().is_some_and(masks_autostart) {
                    report.startup.insert(
                        location.into(),
                        StartupItem {
                            enabled: false,
                            editable: false,
                            revision: [0; 32],
                        },
                    );
                }
                report.rows.push([
                    name.to_string_lossy().into_owned(),
                    source.into(),
                    "—".into(),
                    location.into(),
                ]);
                continue;
            };
            let local = user && !masked;
            report.startup.insert(
                location.into(),
                StartupItem {
                    enabled: entry.enabled && !masked,
                    editable: if local {
                        writable_definition(path)
                    } else {
                        entry.enabled && (!masked || writable_definition(first))
                    },
                    revision: Sha256::digest(text.as_bytes()).into(),
                },
            );
            report.rows.push([
                entry.name.into(),
                source.into(),
                entry.command,
                location.into(),
            ]);
        }
        Ok(report)
    }

    fn apply(&self, change: StartupChange) -> Result<Report, String> {
        if !change.matches(&self.read()?) {
            return Err(STALE.into());
        }
        let path = Path::new(&change.row[3]);
        let dest = self.user.join(path.file_name().ok_or(STALE)?);
        let source = read_text(path).map_err(|_| STALE)?;
        if <[u8; 32]>::from(Sha256::digest(source.as_bytes())) != change.revision {
            return Err(STALE.into());
        }
        if dest == path {
            let entry = autostart(&source).ok_or(STALE)?;
            let updated = entry.changed(change.enabled);
            write_user(path, &source, &updated).map_err(|e| e.to_string())?;
        } else if change.enabled {
            // Only remove the exact TaskManager marker, never another override.
            if read_text(&dest).as_deref().ok() != Some(MASK) || !writable_definition(&dest) {
                return Err(STALE.into());
            }
            fs::remove_file(&dest).map_err(|e| e.to_string())?;
        } else {
            write_mask(&dest).map_err(|e| e.to_string())?;
        }
        let report = self.read()?;
        if !report.rows.contains(&change.row)
            || report
                .startup
                .get(&change.row[3])
                .is_none_or(|s| s.enabled != change.enabled)
        {
            return Err(VERIFY.into());
        }
        Ok(report)
    }
}

fn read_text(path: &Path) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err(io::Error::other("Unsupported desktop file"));
    }
    fs::read_to_string(path)
}

fn writable_definition(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.permissions().readonly() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        if meta.nlink() != 1 || meta.uid() != unsafe { libc::geteuid() } {
            return false;
        }
    }
    true
}

fn write_user(path: &Path, original: &str, updated: &str) -> io::Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| io::Error::other(STALE))?)?;
    file.write_all(updated.as_bytes())?;
    file.as_file()
        .set_permissions(fs::symlink_metadata(path)?.permissions())?;
    file.as_file().sync_all()?;
    if !writable_definition(path) || read_text(path)? != original {
        return Err(io::Error::other(STALE));
    }
    file.persist(path)?;
    Ok(())
}

fn write_mask(dest: &Path) -> io::Result<()> {
    let parent = dest.parent().ok_or_else(|| io::Error::other(STALE))?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(MASK.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(dest)?;
    Ok(())
}

pub(super) fn read() -> Result<Report, String> {
    Roots::current()?.read()
}

#[cfg(target_os = "linux")]
pub(in crate::platform) fn change(change: StartupChange) -> Result<Report, String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "Startup changes unavailable")?;
    Roots::current()?.apply(change)
}

#[cfg(test)]
mod tests {
    use super::*;
    const JOB: &str =
        "[Desktop Entry]\nName=Sync\nType=Application\nExec=/opt/sync --start\nOnlyShowIn=GNOME;\n";
    fn fixture() -> (tempfile::TempDir, Roots) {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user");
        let system = vec![temp.path().join("first"), temp.path().join("second")];
        for dir in &system {
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("job.desktop"), JOB).unwrap();
        }
        (temp, Roots { user, system })
    }
    fn toggle(report: &Report) -> StartupChange {
        assert_eq!(report.rows.len(), 1);
        let row = report.rows[0].clone();
        let item = report.startup[&row[3]];
        StartupChange {
            row,
            enabled: !item.enabled,
            revision: item.revision,
        }
    }
    #[test]
    fn system_toggle_is_a_reversible_user_mask() {
        let (_temp, roots) = fixture();
        let report = roots.read().unwrap();
        assert_eq!(
            Path::new(&report.rows[0][3]),
            roots.system[0].join("job.desktop")
        );
        let disabled = roots.apply(toggle(&report)).unwrap();
        let dest = roots.user.join("job.desktop");
        assert_eq!(fs::read_to_string(&dest).unwrap(), MASK);
        assert!(toggle(&disabled).enabled);
        assert!(roots.apply(toggle(&report)).is_err());
        let restored = roots.apply(toggle(&disabled)).unwrap();
        assert!(!dest.exists());
        assert!(!toggle(&restored).enabled);
        for root in roots.system {
            assert_eq!(fs::read_to_string(root.join("job.desktop")).unwrap(), JOB);
        }
    }
    #[test]
    fn user_entry_wins_and_stale_arguments_abort_the_write() {
        let (_temp, roots) = fixture();
        fs::create_dir(&roots.user).unwrap();
        let path = roots.user.join("job.desktop");
        let text = format!("{JOB}# preserve\nHidden=true\n");
        fs::write(&path, &text).unwrap();
        let report = roots.read().unwrap();
        assert_eq!(report.rows[0][1], "User");
        let revised = text.replace("--start", "--other");
        fs::write(&path, &revised).unwrap();
        assert!(roots.apply(toggle(&report)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), revised);
        let enabled = roots.apply(toggle(&roots.read().unwrap())).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            revised.replace("Hidden=true", "Hidden=false")
        );
        roots.apply(toggle(&enabled)).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), revised);
    }
    #[test]
    fn external_masks_show_disabled_and_never_fall_through_or_get_replaced() {
        let (_temp, roots) = fixture();
        let change = toggle(&roots.read().unwrap());
        fs::create_dir(&roots.user).unwrap();
        let path = roots.user.join("job.desktop");
        let custom = "[Desktop Entry]\nHidden=true\n";
        fs::write(&path, custom).unwrap();
        let disabled = roots.read().unwrap();
        let item = &disabled.startup[&disabled.rows[0][3]];
        assert!(!item.enabled && !item.editable);
        assert!(roots.apply(change).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);
    }
}
