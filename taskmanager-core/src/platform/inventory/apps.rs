//! Display data survives recording. Live authority and filesystem identities do not.
use super::{Report, Row};
use serde::{Deserialize, Serialize};

pub const DEPENDENTS: &str = "Would also remove other packages";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Related {
    pub kind: String,
    pub path: String,
    #[serde(skip)]
    pub revision: [u8; 32],
}

/// Owned by one open process table. A bounded request queue keeps scrolling
/// responsive even when the desktop takes a long time to retrieve artwork.
pub struct ProcessIcons {
    pub requests: std::sync::mpsc::SyncSender<String>,
    pub results: std::sync::mpsc::Receiver<(String, Option<AppIcon>)>,
}

/// Live, top-down straight RGBA. Share pixels across report clones and frames.
#[derive(Clone, Debug)]
pub struct AppIcon(std::sync::Arc<Vec<u8>>);
impl AppIcon {
    pub const SIDE: u32 = 120;
    pub const LEN: usize = (Self::SIDE * Self::SIDE * 4) as usize;

    pub fn new(pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == Self::LEN).then(|| Self(std::sync::Arc::new(pixels)))
    }

    pub fn pixels(&self) -> &std::sync::Arc<Vec<u8>> {
        &self.0
    }
}

/// Package names are unique within their manager and installation scope.
/// Old traces with a package field came exclusively from dpkg.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum PackageSource {
    #[default]
    Debian,
    Rpm,
    FlatpakUser,
    FlatpakSystem,
    /// A current-user Windows app package (MSIX or AppX).
    Msix,
}

impl PackageSource {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn flatpak(self) -> bool {
        matches!(self, Self::FlatpakSystem | Self::FlatpakUser)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Application {
    pub identifier: String,
    /// The live provider has matched this registration to a Windows Installer product.
    #[serde(skip)]
    pub windows_installer: bool,
    /// Several desktop launchers can share one installed package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "PackageSource::is_default")]
    pub package_source: PackageSource,
    #[serde(skip)]
    pub icon: Option<AppIcon>,
    pub publisher: String,
    pub size: Option<u64>,
    pub opened: Option<i64>,
    pub modified: Option<i64>,
    pub related: Option<Vec<Related>>,
    #[serde(skip)]
    pub revision: Option<[u8; 32]>,
}

pub struct Removal {
    pub row: Row,
    pub revision: [u8; 32],
    pub related: Vec<Related>,
}
impl Removal {
    /// Re-resolve the exact bundle in a freshly produced report. Reject missing,
    /// duplicate, replaced and unlisted targets before moving anything.
    pub fn verify(&self, report: &Report) -> Result<usize, String> {
        let mut rows = report
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r[3] == self.row[3]);
        let stale = "Application changed. Refresh and review again.";
        let (index, row) = rows.next().ok_or(stale)?;
        let info = report.apps.get(index).ok_or(stale)?;
        if rows.next().is_some() || row != &self.row || info.revision != Some(self.revision) {
            return Err(stale.into());
        }
        let mut seen = std::collections::HashSet::new();
        for item in &self.related {
            if !seen.insert(&item.path)
                || !info
                    .related
                    .as_ref()
                    .is_some_and(|files| files.contains(item))
            {
                return Err("Related files changed. Refresh and review again.".into());
            }
        }
        Ok(index)
    }
}

pub(super) fn demo() -> Vec<Application> {
    [
        ("calendar", "System", 143, None),
        ("editor", "Studio Tools", 872, Some(3)),
        ("browser", "Open Web", 531, Some(2)),
        ("chat", "Relay", 215, Some(3)),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, publisher, size, count))| {
        let identifier = format!("example.{name}");
        let related = count.map(|n| {
            [
                ("Preferences", "plist"),
                ("Caches", ""),
                ("Application Support", ""),
            ]
            .into_iter()
            .take(n)
            .enumerate()
            .map(|(j, (kind, ext))| {
                let suffix = if ext.is_empty() { "" } else { ".plist" };
                Related {
                    kind: kind.into(),
                    path: format!("~/Library/{kind}/{identifier}{suffix}"),
                    revision: [j as u8; 32],
                }
            })
            .collect()
        });
        Application {
            identifier,
            windows_installer: false,
            icon: None,
            package: None,
            package_source: PackageSource::Debian,
            publisher: publisher.into(),
            size: Some(size * 1024 * 1024),
            opened: Some(1797100800 - i as i64 * 86400),
            modified: Some(1793577600 - i as i64 * 86400),
            related,
            revision: count.map(|_| [i as u8; 32]),
        }
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recordings_preserve_package_scope_without_removal_authority() {
        let mut app = Application {
            package: Some("editor".into()),
            revision: Some([42; 32]),
            ..Default::default()
        };
        let old = serde_json::to_value(&app).unwrap();
        assert!(old.get("package_source").is_none());
        assert_eq!(
            serde_json::from_value::<Application>(old)
                .unwrap()
                .package_source,
            PackageSource::Debian
        );
        app.package_source = PackageSource::FlatpakSystem;
        let replay: Application =
            serde_json::from_value(serde_json::to_value(&app).unwrap()).unwrap();
        assert_eq!(replay.package_source, app.package_source);
        assert_eq!(replay.revision, None);
    }

    #[test]
    fn icons_are_shared_and_never_embedded_in_recordings() {
        assert!(AppIcon::new(vec![0; AppIcon::LEN - 1]).is_none());
        let mut app = demo().remove(1);
        let trace = serde_json::to_vec(&app).unwrap();
        let icon = AppIcon::new(vec![255; AppIcon::LEN]).unwrap();
        app.icon = Some(icon.clone());
        app.windows_installer = true;
        assert!(std::sync::Arc::ptr_eq(
            icon.pixels(),
            app.clone().icon.unwrap().pixels()
        ));
        assert_eq!(trace, serde_json::to_vec(&app).unwrap());
        assert!(serde_json::from_slice::<Application>(&trace)
            .unwrap()
            .icon
            .is_none());
    }

    #[test]
    fn reject_substitution_duplicates_and_files_from_a_different_app() {
        let mut report = super::super::sample(super::super::Request::Applications);
        let item = &report.apps[1];
        let mut choice = Removal {
            row: report.rows[1].clone(),
            revision: item.revision.unwrap(),
            related: item.related.clone().unwrap(),
        };
        assert_eq!(choice.verify(&report), Ok(1));
        choice.related.push(choice.related[0].clone());
        assert!(choice.verify(&report).is_err());
        choice.related = report.apps[2].related.clone().unwrap();
        assert!(choice.verify(&report).is_err());
        choice.related.clear();
        report.apps[1].revision = None;
        assert!(choice.verify(&report).is_err());
    }
}
