//! Filter tracked file rows without walking the filesystem or changing scan
//! totals. Interpret paths from the recorded OS, which may differ from ours.
use super::*;

impl Scope {
    pub(super) fn title<'a>(self, report: &'a Report, f: &Fonts) -> Option<&'a str> {
        match self {
            Self::Type(i) => Some(f.tr(KINDS.get(i)?)),
            Self::Folder(100) => Some(f.tr("Files at root")),
            Self::Folder(101) => Some(f.tr("Other folders")),
            Self::Folder(i) => Some(&report.scan.as_ref()?.folders.get(i)?.0),
        }
    }
    pub(in crate::ui::pages::inventory) fn includes(
        self,
        report: &Report,
        row: &[String; 4],
    ) -> bool {
        match self {
            Self::Type(i) => kind(&row[2]) == i,
            Self::Folder(i) => {
                let Some(summary) = report.scan.as_ref() else {
                    return false;
                };
                let Some(folder) = first_component(&summary.root, &row[3]) else {
                    return false;
                };
                match i {
                    100 => folder.is_empty(),
                    101 => {
                        !folder.is_empty()
                            && !summary.folders.iter().take(100).any(|v| v.0 == folder)
                    }
                    _ => summary.folders.get(i).is_some_and(|v| v.0 == folder),
                }
            }
        }
    }
}

// A bare file at the scan root belongs to "Files at root". An unrelated
// path (including a same-prefix sibling) belongs to no group.
fn first_component<'a>(root: &str, path: &'a str) -> Option<&'a str> {
    let sep = if root.contains('\\') && !root.starts_with('/') {
        '\\'
    } else {
        '/'
    };
    let relative = path
        .strip_prefix(root.trim_end_matches(sep))?
        .strip_prefix(sep)?;
    if relative.is_empty() {
        return None;
    }
    Some(relative.split_once(sep).map_or("", |(name, _)| name))
}

pub(super) fn mount(root: &str, volumes: &[[String; 4]]) -> Option<usize> {
    volumes
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let path = &r[3];
            !path.is_empty() && (root == path || first_component(path, root).is_some())
        })
        .max_by_key(|(_, r)| r[3].len())
        .map(|(i, _)| i)
}

impl Disk {
    pub(super) fn inspect(&self, scope: Option<Scope>) {
        self.files.view.scope.set(scope);
        self.focus.set(None);
        let leaving_groups = self.group.replace(0) != 0;
        // Text entered in group view matched the category name, not a path.
        if leaving_groups {
            self.search.borrow_mut().clear();
        }
        self.files.update(|d| {
            if leaving_groups {
                d.query.clear();
            }
            d.scope = scope;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_deepest_mount_without_partial_names() {
        let rows = ["/", "/Volumes/One", "/Volumes/One/Two", "D:\\"]
            .map(|p| ["", "", "", p].map(String::from));
        assert_eq!(mount("/Volumes/One/Two/folder", &rows), Some(2));
        assert_eq!(mount("/Volumes/One/TwoMore", &rows), Some(1));
        assert_eq!(mount("/Volumes/Only", &rows), Some(0));
        assert_eq!(mount(r"D:\Work", &rows), Some(3));
    }
    #[test]
    fn paths_respect_root_boundaries_on_either_host() {
        assert_eq!(
            first_component("/", "/Media/Recordings/clip.mov"),
            Some("Media")
        );
        assert_eq!(first_component("/a", "/another/x"), None);
        assert_eq!(first_component("/a/", "/a/file"), Some(""));
        assert_eq!(first_component(r"C:\", r"C:\Data\file"), Some("Data"));
        assert_eq!(
            first_component(r"\\host\share", r"\\host\share\file"),
            Some("")
        );
        assert_eq!(
            first_component("/a", r"/a/back\slash/file"),
            Some(r"back\slash")
        );
    }
}
