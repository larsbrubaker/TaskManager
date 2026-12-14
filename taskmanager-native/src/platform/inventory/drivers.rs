//! Match loaded macOS kernel extensions to standard on-disk bundles by ID.
//! No loading, unloading, or execution of bundle contents.
use super::{apps, output, Report};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use taskmanager_core::platform::{
    inventory::DriverInfo,
    parse::reports::{module, module_details, module_wired},
};

const ROOTS: [&str; 2] = ["/System/Library/Extensions", "/Library/Extensions"];

fn bundle(path: &Path) -> Option<(String, String)> {
    if path.extension()? != "kext" || !path.is_dir() || path.canonicalize().ok()? != path {
        return None;
    }
    let plist = path.join("Contents/Info.plist");
    if plist.canonicalize().ok()? != plist {
        return None;
    }
    let meta = plist.metadata().ok()?;
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    let (id, version) = apps::info(&fs::read(plist).ok()?)?;
    (!id.is_empty()).then_some((id, version))
}

pub fn verified(id: &str, location: &str) -> Option<PathBuf> {
    let path = Path::new(location);
    if !ROOTS
        .iter()
        .any(|root| path.parent() == Some(Path::new(root)))
    {
        return None;
    }
    (bundle(path)?.0 == id).then(|| path.to_owned())
}

fn info(id: &str, wired: Option<u64>, path: Option<String>) -> DriverInfo {
    // Namespace classification, not a code-signature or publisher check.
    let apple = id.starts_with("com.apple.");
    DriverInfo {
        module: None,
        wired,
        // Only count a standalone extension when a bundle was located.
        extension: path.is_some(),
        path,
        third_party: id.contains('.').then_some(!apple),
        vendor: if apple { "Apple".into() } else { String::new() },
    }
}

fn listing(text: &str, roots: &[&str]) -> Result<Report, String> {
    let mut report = Report {
        note: "Kernel extensions · origin by bundle ID".into(),
        ..Default::default()
    };
    let mut bundles = BTreeMap::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some((id, version)) = bundle(&path) else {
                continue;
            };
            let Some(location) = path.to_str() else {
                continue;
            };
            // A duplicate ID does not uniquely identify a reveal target.
            bundles
                .entry(id)
                .and_modify(|value| *value = None)
                .or_insert(Some((location.to_owned(), version)));
        }
    }
    for line in text.lines() {
        let Some(row) = module(line) else { continue };
        let path = bundles.remove(&row[3]).flatten().map(|p| p.0);
        let mut driver = info(&row[3], module_wired(line), path);
        driver.module = module_details(line);
        report.drivers.push(driver);
        report.rows.push(row);
    }
    if report.rows.is_empty() {
        return Err("Could not interpret the system listing".into());
    }
    for (id, entry) in bundles {
        let Some((path, version)) = entry else {
            continue;
        };
        let name = Path::new(&path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        report.drivers.push(info(&id, None, Some(path)));
        report.rows.push([name, "Not loaded".into(), version, id]);
    }
    Ok(report)
}

pub fn read() -> Result<Report, String> {
    listing(&output("/usr/bin/kmutil", &["showloaded"])?, &ROOTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_by_id_keep_loaded_version_and_skip_links() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for (name, id) in [("Alpha", "com.apple.test"), ("Beta", "org.demo.usb")] {
            let contents = root.join(format!("{name}.kext/Contents"));
            fs::create_dir_all(&contents).unwrap();
            fs::write(contents.join("Info.plist"),format!("<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleVersion</key><string>3</string></dict></plist>")).unwrap();
        }
        std::os::unix::fs::symlink(root.join("Alpha.kext"), root.join("Alias.kext")).unwrap();
        let rows = listing(
            "1 2 0x0 0x2000 0x10 com.apple.test (2)",
            &[root.to_str().unwrap()],
        )
        .unwrap();
        assert_eq!(rows.rows.len(), 2);
        assert_eq!(rows.rows[0][2], "2");
        assert_eq!(rows.drivers[0].wired, Some(16));
        let module = rows.drivers[0].module.as_ref().unwrap();
        assert_eq!(module.references, Some(2));
        assert_eq!(module.image_size, Some(8192));
        assert!(rows.drivers[1].module.is_none());
        assert_eq!(rows.drivers[1].wired, None);
        assert_eq!(rows.drivers[1].third_party, Some(true));
        assert_eq!(rows.rows[1][1], "Not loaded");
        let path = rows.drivers[0].path.as_deref().unwrap();
        assert!(verified("com.apple.test", path).is_none());
        assert!(listing("Index Refs Address Size Wired Name", &[]).is_err());
    }
}
