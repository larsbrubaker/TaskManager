//! Portable disk scan data. The top-file list is bounded independently from
//! the totals, which include every regular file the walker could measure.
use super::inventory::{Report, Request};
use crate::format::format_bytes;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

pub const KINDS: [&str; 7] = [
    "Media",
    "Documents",
    "Code",
    "Archives",
    "Applications",
    "System",
    "Other",
];

pub fn kind(extension: &str) -> usize {
    match extension.to_ascii_lowercase().as_str() {
        "mp4" | "mov" | "mp3" | "wav" | "m4a" | "flac" | "png" | "jpg" | "jpeg" | "heic"
        | "mkv" | "webp" | "tif" | "tiff" | "gif" | "avi" => 0,
        "pdf" | "doc" | "docx" | "rtf" | "csv" | "xls" | "xlsx" | "pptx" | "txt" | "md"
        | "pages" => 1,
        "rs" | "py" | "ts" | "js" | "c" | "cpp" | "cs" | "html" | "css" | "h" | "swift"
        | "java" | "go" | "json" | "rb" => 2,
        "zip" | "7z" | "xz" | "gz" | "tar" | "dmg" | "rar" | "iso" | "bz2" | "zst" => 3,
        "app" | "pkg" | "apk" | "exe" | "msi" | "deb" | "rpm" => 4,
        "dll" | "dylib" | "sys" | "so" | "kext" | "bin" | "log" => 5,
        _ => 6,
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    pub root: String,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub limited: bool,
    pub types: [u64; 7],
    pub folders: Vec<(String, u64)>,
    #[serde(default)]
    pub folder_types: Vec<usize>,
    #[serde(default)]
    pub direct: u64,
}
impl Summary {
    pub fn set_folders(&mut self, folders: impl IntoIterator<Item = (String, [u64; 7])>) {
        let mut by_size: Vec<_> = folders
            .into_iter()
            .map(|(name, types)| {
                let bytes = types.iter().copied().fold(0u64, u64::saturating_add);
                let major = (0..types.len()).max_by_key(|&i| types[i]).unwrap_or(6);
                (name, bytes, major)
            })
            .collect();
        by_size.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        self.direct = self
            .bytes
            .saturating_sub(by_size.iter().map(|v| v.1).fold(0u64, u64::saturating_add));
        (self.folders, self.folder_types) = by_size
            .into_iter()
            .take(100)
            .map(|(k, v, c)| ((k, v), c))
            .unzip();
    }
    pub fn add(&mut self, extension: &str, size: u64) {
        self.bytes = self.bytes.saturating_add(size);
        self.files += 1;
        let group = &mut self.types[kind(extension)];
        *group = group.saturating_add(size);
    }
}
#[derive(Clone)]
pub enum Target {
    Downloads,
    Choose,
    Root(PathBuf),
}
/// Session-only metadata. Record the time on the worker, even if the UI
/// does not collect the result until the next visit to the foreground.
#[derive(Clone)]
pub struct CompletedScan {
    pub target: Target,
    pub report: Report,
    pub finished: web_time::SystemTime,
}

impl Event {
    pub fn completed(report: Report, target: Target) -> Self {
        Self::Done(Box::new(CompletedScan {
            target,
            report,
            finished: web_time::SystemTime::now(),
        }))
    }
}

pub enum Event {
    Progress {
        root: String,
        files: u64,
        bytes: u64,
        errors: u64,
    },
    Done(Box<CompletedScan>),
    Cancelled,
    Failed(String),
}
pub struct Job {
    pub updates: mpsc::Receiver<Event>,
    cancelled: Arc<AtomicBool>,
}
impl Job {
    pub fn channel() -> (Self, mpsc::Sender<Event>, Arc<AtomicBool>) {
        let (tx, updates) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        (
            Self {
                updates,
                cancelled: cancelled.clone(),
            },
            tx,
            cancelled,
        )
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub(super) fn demo(target: Target) -> Result<Job, String> {
    let (job, tx, _) = Job::channel();
    let report = match &target {
        Target::Downloads => super::inventory::sample(Request::Downloads),
        Target::Choose => return Err("Select a simulated volume".into()),
        Target::Root(path) => {
            let root = path.to_string_lossy().to_string();
            let mut summary = Summary {
                root: root.clone(),
                ..Default::default()
            };
            let mut report = Report::default();
            let mut folders = std::collections::BTreeMap::new();
            for i in 0..100 {
                let (folder, title, ext) = [
                    ("Media", "Studio", "mov"),
                    ("Projects", "Release", "zip"),
                    ("Applications", "Editor", "pkg"),
                    ("Media", "Interview", "mp4"),
                    ("Documents", "Portfolio", "pdf"),
                    ("System", "Library", "dylib"),
                    ("Projects", "Scene", "bin"),
                    ("Media", "Photo", "tiff"),
                    ("Projects", "Assets", "json"),
                ][i % 9];
                let size = (28_000_000_000. / (i as f64 + 1.).powf(1.16)) as u64;
                let name = format!("{title} {:02}.{ext}", 1 + i / 9);
                summary.add(ext, size);
                folders.entry(folder.to_owned()).or_insert([0u64; 7])[kind(ext)] += size;
                report.file_sizes.push(size);
                report.rows.push([
                    name.clone(),
                    format_bytes(size),
                    ext.into(),
                    format!("{}/{folder}/{name}", root.trim_end_matches('/')),
                ]);
            }
            summary.set_folders(folders);
            report.scan = Some(summary);
            report.note = "Simulated inventory · sample scan".into();
            report
        }
    };
    let _ = tx.send(Event::completed(report, target));
    Ok(job)
}
