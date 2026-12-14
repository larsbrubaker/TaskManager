//! Inspect local macOS bundles and exact bundle-ID matches. A removal never
//! runs application code or falls back to permanently deleting a file.
use super::Report;
use core_foundation::{
    array::CFArray,
    base::{CFType, TCFType},
    data::CFData,
    date::CFDate,
    dictionary::CFDictionary,
    number::CFNumber,
    propertylist,
    string::CFString,
};
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSFileManager, NSString, NSURL};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    ffi::c_void,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr::null,
};
use taskmanager_core::platform::inventory::apps::{Application, Related, Removal};

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn MDItemCreate(allocator: *const c_void, path: *const c_void) -> *const c_void;
    fn MDItemCopyAttribute(item: *const c_void, name: *const c_void) -> *const c_void;
}

fn metadata(location: &str, app: &mut Application) {
    let path = CFString::new(location);
    // SAFETY: the path is a live CFString. A null allocator selects the default.
    let raw = unsafe { MDItemCreate(null(), path.as_CFTypeRef()) };
    if raw.is_null() {
        return;
    }
    // SAFETY: MDItemCreate returned an owned CF object.
    let item = unsafe { CFType::wrap_under_create_rule(raw) };
    let attr = |key: &str| {
        let key = CFString::new(key);
        // SAFETY: both arguments are live. Copy returns an owned value or null.
        let raw = unsafe { MDItemCopyAttribute(item.as_CFTypeRef(), key.as_CFTypeRef()) };
        (!raw.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(raw) })
    };
    app.size = attr("kMDItemFSSize")
        .and_then(|v| v.downcast::<CFNumber>())
        .and_then(|n| n.to_i64())
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| *n > 0);
    app.opened = attr("kMDItemLastUsedDate")
        .and_then(|v| v.downcast::<CFDate>())
        .map(|d| d.abs_time() as i64 + 978307200);
    if let Some(authors) = attr("kMDItemAuthors").and_then(|v| v.downcast::<CFArray>()) {
        if let Some(first) = authors.get(0) {
            // SAFETY: the array owns its CF objects while we retain this one.
            if let Some(name) =
                unsafe { CFType::wrap_under_get_rule(*first) }.downcast::<CFString>()
            {
                app.publisher = name.to_string()
            }
        }
    }
}

pub(super) fn info(data: &[u8]) -> Option<(String, String)> {
    let (raw, _) = propertylist::create_with_data(CFData::from_buffer(data), 0).ok()?;
    // SAFETY: a successful create returns one owned property list.
    let dict = unsafe { CFType::wrap_under_create_rule(raw) }.downcast::<CFDictionary>()?;
    let get = |key: &str| {
        let key = CFString::new(key);
        let ptr = *dict.find(key.as_CFTypeRef())?;
        // SAFETY: all parsed values are CF property list types. Check the type before use.
        Some(
            unsafe { CFType::wrap_under_get_rule(ptr) }
                .downcast::<CFString>()?
                .to_string(),
        )
    };
    let version = get("CFBundleShortVersionString")
        .or_else(|| get("CFBundleVersion"))
        .unwrap_or_else(|| "—".into());
    Some((get("CFBundleIdentifier").unwrap_or_default(), version))
}

fn identity(path: &Path) -> Option<[u8; 32]> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !(meta.is_dir() || meta.is_file()) || fs::canonicalize(path).ok()? != path {
        return None;
    }
    let mut hash = Sha256::new();
    for part in [
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.ctime() as u64,
        meta.ctime_nsec() as u64,
    ] {
        hash.update(part.to_le_bytes());
    }
    Some(hash.finalize().into())
}

fn bundle(path: &Path) -> Option<(String, String, [u8; 32])> {
    let info_path = path.join("Contents/Info.plist");
    let stamp = identity(path)?;
    let plist = identity(&info_path)?;
    if fs::metadata(&info_path).ok()?.len() > 8 * 1024 * 1024 {
        return None;
    }
    let bytes = fs::read(info_path).ok()?;
    let (identifier, version) = info(&bytes)?;
    let mut hash = Sha256::new();
    hash.update(stamp);
    hash.update(plist);
    hash.update(bytes);
    Some((identifier, version, hash.finalize().into()))
}

fn valid_id(id: &str) -> bool {
    id.contains('.')
        && !id.to_ascii_lowercase().starts_with("com.apple.")
        && id.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn related(library: &Path, id: &str) -> Option<Vec<Related>> {
    let mut matches = vec![];
    for (kind, suffix) in [
        ("Preferences", ".plist"),
        ("Caches", ""),
        ("Application Support", ""),
        ("Saved Application State", ".savedState"),
        ("Logs", ""),
    ] {
        let path = library.join(kind).join(format!("{id}{suffix}"));
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                if let Some(revision) = identity(&path) {
                    matches.push(Related {
                        kind: kind.into(),
                        path: path.to_str()?.into(),
                        revision,
                    });
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(matches)
}

struct Catalog {
    roots: Vec<(PathBuf, &'static str, bool)>,
    library: Option<PathBuf>,
}
impl Catalog {
    fn local() -> Self {
        let mut roots = vec![
            (PathBuf::from("/Applications"), "Shared", true),
            (PathBuf::from("/System/Applications"), "System", false),
            (
                PathBuf::from("/System/Applications/Utilities"),
                "Utilities",
                false,
            ),
        ];
        let home = dirs::home_dir();
        if let Some(home) = &home {
            roots.push((home.join("Applications"), "User", true))
        }
        Self {
            roots,
            library: home.map(|h| h.join("Library")),
        }
    }
    fn scan(&self) -> Result<Report, String> {
        let mut report = Report {
            note: "Application bundles in standard Applications folders".into(),
            ..Default::default()
        };
        let mut ids = HashMap::new();
        let mut readable = false;
        let this_app = std::env::current_exe()
            .ok()
            .and_then(|p| p.canonicalize().ok());
        for (root, group, can_remove) in &self.roots {
            let Ok(entries) = fs::read_dir(root) else {
                continue;
            };
            readable = true;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "app")
                    || !entry.file_type().is_ok_and(|t| t.is_dir())
                {
                    continue;
                }
                let Some(location) = path.to_str() else {
                    continue;
                };
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let mut app = Application {
                    modified: entry.metadata().ok().map(|m| m.mtime()),
                    ..Default::default()
                };
                let mut version = "—".to_string();
                if let Some((id, v, revision)) = bundle(&path) {
                    *ids.entry(id.to_ascii_lowercase()).or_insert(0usize) += 1;
                    if *can_remove
                        && valid_id(&id)
                        && this_app.as_ref().is_some_and(|exe| !exe.starts_with(&path))
                    {
                        app.revision = Some(revision);
                    }
                    app.identifier = id;
                    version = v;
                }
                metadata(location, &mut app);
                report
                    .rows
                    .push([name, version, group.to_string(), location.into()]);
                report.apps.push(app);
            }
        }
        if !readable {
            return Err("Application folders unavailable".into());
        }
        for app in &mut report.apps {
            if valid_id(&app.identifier)
                && ids.get(&app.identifier.to_ascii_lowercase()) == Some(&1)
            {
                app.related = self
                    .library
                    .as_ref()
                    .and_then(|lib| related(lib, &app.identifier));
            }
        }
        Ok(report)
    }

    fn apply(
        &self,
        choice: Removal,
        mut trash: impl FnMut(&Path) -> Result<(), String>,
        running: impl FnOnce(&str) -> bool,
    ) -> Result<Report, String> {
        let before = self.scan()?;
        let index = choice.verify(&before)?;
        if running(&before.apps[index].identifier) {
            return Err("Quit the application before uninstalling it.".into());
        }
        let path = Path::new(&choice.row[3]);
        if bundle(path).is_none_or(|(_, _, revision)| revision != choice.revision) {
            return Err("Application changed. Refresh and review again.".into());
        }
        trash(path)?;
        let mut note = "Moved to Trash".to_string();
        for file in &choice.related {
            let path = Path::new(&file.path);
            if identity(path) != Some(file.revision) {
                note = format!(
                    "App moved. Related file changed and was kept · {}",
                    file.path
                );
                break;
            }
            if let Err(error) = trash(path) {
                note = format!("App moved. Could not move {} · {error}", file.path);
                break;
            }
        }
        let mut report = self
            .scan()
            .map_err(|_| "App moved. Refresh the application list.")?;
        report.note = note;
        Ok(report)
    }
}

pub(super) fn icon(location: &str) -> Option<taskmanager_core::platform::inventory::apps::AppIcon> {
    use objc2_app_kit::NSWorkspace;
    use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use taskmanager_core::platform::inventory::apps::AppIcon;
    objc2::rc::autoreleasepool(|_| {
        let side = AppIcon::SIDE as usize;
        let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(side as f64, side as f64));
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(location));
        let mut proposal = rect;
        // SAFETY: proposal is writable for this call. There are no hint objects.
        let src = unsafe { image.CGImageForProposedRect_context_hints(&mut proposal, None, None) }?;
        let rgb = CGColorSpace::new_device_rgb()?;
        let mut pixels = vec![0u8; AppIcon::LEN];
        {
            // SAFETY: the fixed buffer has side full rows of RGBA8, stays allocated
            // and exclusively borrowed until the drawing context is released.
            let ctx = unsafe {
                CGBitmapContextCreate(
                    pixels.as_mut_ptr().cast(),
                    side,
                    side,
                    8,
                    side * 4,
                    Some(&rgb),
                    CGImageAlphaInfo::PremultipliedLast.0,
                )
            }?;
            CGContext::draw_image(Some(&ctx), rect, Some(&src));
        }
        agg_gui::framebuffer::unpremultiply_rgba_inplace(&mut pixels);
        if pixels.as_chunks::<4>().0.iter().any(|px| px[3] != 0) {
            AppIcon::new(pixels)
        } else {
            None
        }
    })
}

// Keep AppKit lookups out of the fresh identity check before a move.
fn with_icons(mut report: Report) -> Report {
    for (app, row) in report.apps.iter_mut().zip(&report.rows) {
        app.icon = icon(&row[3]);
    }
    report
}

pub fn read() -> Result<Report, String> {
    Catalog::local().scan().map(with_icons)
}

fn move_to_trash(path: &Path) -> Result<Option<objc2::rc::Retained<NSURL>>, String> {
    let path = NSString::from_str(path.to_str().ok_or("Invalid path")?);
    let url = NSURL::fileURLWithPath(&path);
    let mut destination = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut destination))
        .map_err(|e| e.to_string())?;
    Ok(destination)
}

pub fn uninstall(choice: Removal) -> Result<Report, String> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "Uninstall unavailable")?;
    objc2::rc::autoreleasepool(|_| {
        Catalog::local().apply(
            choice,
            |path| move_to_trash(path).map(|_| ()),
            |id| {
                NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
                    id,
                ))
                .count()
                    > 0
            },
        )
    })
    .map(with_icons)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Catalog, Removal) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let bundle = root.join("Example.app/Contents");
        let library = root.join("Library");
        fs::create_dir_all(&bundle).unwrap();
        fs::write(bundle.join("Info.plist"),r#"<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.example.app</string><key>CFBundleShortVersionString</key><string>1.2</string></dict></plist>"#).unwrap();
        fs::create_dir_all(library.join("Preferences")).unwrap();
        fs::write(library.join("Preferences/org.example.app.plist"), "A").unwrap();
        fs::create_dir_all(library.join("Caches/org.example.app")).unwrap();
        fs::create_dir_all(library.join("Caches/org.example.app.extra")).unwrap();
        fs::create_dir_all(library.join("Application Support")).unwrap();
        std::os::unix::fs::symlink(&root, library.join("Application Support/org.example.app"))
            .unwrap();
        let catalog = Catalog {
            roots: vec![(root, "User", true)],
            library: Some(library),
        };
        let report = catalog.scan().unwrap();
        let info = &report.apps[0];
        assert_eq!(report.rows[0][1], "1.2");
        assert_eq!(info.related.as_ref().unwrap().len(), 2);
        let choice = Removal {
            row: report.rows[0].clone(),
            revision: info.revision.unwrap(),
            related: vec![info.related.as_ref().unwrap()[0].clone()],
        };
        (temp, catalog, choice)
    }

    /// Explicitly opt in because Foundation uses the logged-in user's Trash.
    /// Catalog roots and every source path stay inside this test's temp dir.
    #[test]
    fn live_trash_round_trip() {
        if std::env::var("TASKMANAGER_CHECK_TRASH").as_deref() != Ok("1") {
            return;
        }
        let (temp, catalog, choice) = fixture();
        let root = temp.path().canonicalize().unwrap();
        let bundle = root.join("Example.app");
        let plist = root.join("Library/Preferences/org.example.app.plist");
        let keep = root.join("Library/Caches/org.example.app");
        let original = fs::read(bundle.join("Contents/Info.plist")).unwrap();
        objc2::rc::autoreleasepool(|_| {
            let mut moved = vec![];
            let result = catalog.apply(
                choice,
                |path| {
                    if path != bundle && path != plist {
                        return Err("Outside the test fixture".into());
                    }
                    let target = move_to_trash(path)?.ok_or("Missing Trash destination")?;
                    moved.push((path.to_owned(), target));
                    Ok(())
                },
                |_| false,
            );
            let absent = !bundle.exists() && !plist.exists() && keep.is_dir();
            // Restore before asserting, including on a partial move. Use only
            // the exact URLs returned by Foundation, never search the Trash.
            let restored: Vec<_> = moved
                .iter()
                .map(|(source, url)| {
                    let dest =
                        NSURL::fileURLWithPath(&NSString::from_str(source.to_str().unwrap()));
                    NSFileManager::defaultManager()
                        .moveItemAtURL_toURL_error(url, &dest)
                        .map_err(|e| e.to_string())
                })
                .collect();
            let report = result.unwrap();
            assert_eq!(restored, [Ok(()), Ok(())], "{}", report.note);
            assert!(absent && report.rows.is_empty());
            assert_eq!(report.note, "Moved to Trash");
        });
        assert_eq!(
            fs::read(bundle.join("Contents/Info.plist")).unwrap(),
            original
        );
        assert_eq!(fs::read(plist).unwrap(), b"A");
        assert_eq!(catalog.scan().unwrap().rows.len(), 1);
    }

    #[test]
    fn moves_only_the_reviewed_bundle_and_checked_files() {
        let (temp, catalog, choice) = fixture();
        let bin = temp.path().join("Trash");
        fs::create_dir(&bin).unwrap();
        let report = catalog
            .apply(
                choice,
                |path| {
                    fs::rename(path, bin.join(path.file_name().unwrap())).map_err(|e| e.to_string())
                },
                |_| false,
            )
            .unwrap();
        assert!(report.rows.is_empty());
        assert!(bin.join("Example.app").is_dir());
        assert!(bin.join("org.example.app.plist").is_file());
        assert!(temp.path().join("Library/Caches/org.example.app").is_dir());
        assert!(temp
            .path()
            .join("Library/Caches/org.example.app.extra")
            .is_dir());
    }

    #[test]
    fn refuses_stale_protected_and_running_apps_before_trash() {
        for case in 0..5 {
            let (temp, mut catalog, choice) = fixture();
            match case {
                0 => fs::write(&choice.related[0].path, "replaced").unwrap(),
                1 => fs::write(
                    temp.path().join("Example.app/Contents/Info.plist"),
                    "replaced",
                )
                .unwrap(),
                2 => catalog.roots[0].2 = false,
                3 => {
                    let p = temp.path().join("Example.app");
                    fs::rename(&p, temp.path().join("Backup")).unwrap();
                    std::os::unix::fs::symlink(temp.path().join("Backup"), p).unwrap();
                }
                _ => {}
            }
            assert!(catalog
                .apply(choice, |_| panic!("unexpected move"), |_| case == 4)
                .is_err());
        }
        for id in [
            "bad/../id",
            "com.apple.Example",
            "..",
            "org.test/Other",
            "com..other",
        ] {
            assert!(!valid_id(id));
        }
    }

    #[test]
    fn partial_failure_refreshes_the_inventory_and_keeps_the_failed_file() {
        let (temp, catalog, choice) = fixture();
        let report = catalog
            .apply(
                choice,
                |path| {
                    if path.is_dir() {
                        fs::rename(path, temp.path().join("moved")).unwrap();
                        Ok(())
                    } else {
                        Err("Denied".into())
                    }
                },
                |_| false,
            )
            .unwrap();
        assert!(report.rows.is_empty());
        assert!(report.note.contains("Denied"));
        assert!(temp
            .path()
            .join("Library/Preferences/org.example.app.plist")
            .exists());
    }
}
