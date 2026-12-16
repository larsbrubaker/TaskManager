//! Scan on a dedicated worker with a small parallel directory pool. Leave
//! metadata for links alone. File sizes are logical lengths, including hard links.
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use taskmanager_core::{
    format::format_bytes,
    platform::{
        disk::{kind, Event, Job, Summary, Target},
        inventory::Report,
    },
};

pub fn start(target: Target) -> Result<Job, String> {
    let (job, tx, stop) = Job::channel();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("disk-scan".into())
        .spawn(move || {
            let chosen = match &target {
                Target::Choose => rfd::FileDialog::new().pick_folder().map(Target::Root),
                _ => Some(target),
            };
            let result = if let Some(target) = chosen {
                let root = match &target {
                    Target::Root(path) => Some(path.clone()),
                    Target::Downloads => dirs::download_dir(),
                    Target::Choose => None,
                };
                let limit = matches!(target, Target::Downloads).then_some(100_000);
                let run = root
                    .ok_or_else(|| "Downloads folder unavailable".into())
                    .and_then(|path| {
                        walk(path, limit, stop.clone(), |progress| {
                            let _ = tx.send(progress);
                            queue.signal_async_state_change();
                        })
                    });
                match run {
                    Ok(report) => Event::completed(report, target),
                    Err(_) if stop.load(Ordering::Relaxed) => Event::Cancelled,
                    Err(error) => Event::Failed(error),
                }
            } else {
                Event::Cancelled
            };
            if tx.send(result).is_ok() {
                queue.signal_async_state_change();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(job)
}

pub(super) fn downloads(root: PathBuf) -> Result<Report, String> {
    walk(root, Some(100_000), Arc::default(), |_| {})
}

fn walk(
    root: PathBuf,
    limit: Option<usize>,
    stop: Arc<AtomicBool>,
    mut progress: impl FnMut(Event),
) -> Result<Report, String> {
    if !fs::symlink_metadata(&root)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("Select a folder that is not a symbolic link".into());
    }
    let mut summary = Summary {
        root: root.display().to_string(),
        ..Default::default()
    };
    let mut folders = HashMap::new();
    let mut largest = BinaryHeap::new();
    let cancel = stop.clone();
    let walker = jwalk::WalkDir::new(&root)
        .skip_hidden(false)
        .follow_links(false)
        .parallelism(jwalk::Parallelism::RayonNewPool(4))
        .process_read_dir(move |_, _, _, entries| {
            if cancel.load(Ordering::Relaxed) {
                entries.clear();
            }
        });
    let mut last = Instant::now();
    for (index, entry) in walker.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("Scan stopped".into());
        }
        if limit.is_some_and(|max| index > max) {
            summary.limited = true;
            break;
        }
        if index == 0 || last.elapsed() >= Duration::from_millis(100) {
            progress(Event::Progress {
                root: summary.root.clone(),
                files: summary.files,
                bytes: summary.bytes,
                errors: summary.skipped,
            });
            last = Instant::now();
        }
        let entry = match entry {
            Ok(e) => e,
            Err(e) if index == 0 => return Err(e.to_string()),
            Err(_) => {
                summary.skipped += 1;
                continue;
            }
        };
        if let Some(e) = entry.read_children_error {
            if entry.depth == 0 {
                return Err(e.to_string());
            }
            summary.skipped += 1;
            continue;
        }
        if !entry.file_type().is_file() || entry.path_is_symlink() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            summary.skipped += 1;
            continue;
        };
        let path = entry.path();
        let size = meta.len();
        let extension = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        summary.add(extension, size);
        if let Ok(relative) = entry.parent_path().strip_prefix(&root) {
            if let Some(folder) = relative.iter().next() {
                let total =
                    &mut folders.entry(folder.to_owned()).or_insert([0u64; 7])[kind(extension)];
                *total = total.saturating_add(size);
            }
        }
        largest.push(Reverse((size, path)));
        if largest.len() > 100 {
            largest.pop();
        }
    }
    summary.set_folders(
        folders
            .into_iter()
            .map(|(name, sizes)| (name.to_string_lossy().into_owned(), sizes)),
    );
    let mut report = Report {
        note: format!(
            "{} · {} files · {} logical size · {} errors{}",
            summary.root,
            summary.files,
            format_bytes(summary.bytes),
            summary.skipped,
            if summary.limited {
                " · scan limit reached"
            } else {
                ""
            }
        ),
        scan: Some(summary),
        ..Default::default()
    };
    for Reverse((size, path)) in largest.into_sorted_vec() {
        report.file_sizes.push(size);
        report.rows.push([
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            format_bytes(size),
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path.display().to_string(),
        ]);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn totals_include_hidden_and_unlisted_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_owned();
        fs::create_dir_all(root.join("photos/.raw")).unwrap();
        for i in 0..110 {
            fs::write(root.join(format!("photos/.raw/{i}.JPG")), [1u8; 10]).unwrap();
        }
        fs::write(root.join("readme.md"), b"test").unwrap();
        let report = downloads(root).unwrap();
        let s = report.scan.unwrap();
        assert_eq!(s.direct, 4);
        assert_eq!(s.folder_types, vec![0]);
        assert_eq!(s.files, 111);
        assert_eq!(s.bytes, 1104);
        assert_eq!(s.types[..2], [1100, 4]);
        assert_eq!(s.folders, vec![("photos".into(), 1100)]);
        assert_eq!(report.rows.len(), 100);
        assert_eq!(report.file_sizes, vec![10; 100]);
    }
    #[test]
    fn stop_and_limit_are_distinct() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_owned();
        for name in ["a", "b", "c"] {
            fs::write(root.join(name), b"data").unwrap();
        }
        let result = walk(root.clone(), Some(2), Arc::default(), |_| {})
            .unwrap()
            .scan
            .unwrap();
        assert!(result.limited);
        assert_eq!(result.files, 2);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        assert!(walk(root, None, stop, move |_| cancel
            .store(true, Ordering::Relaxed))
        .is_err());
    }
}

#[cfg(test)]
#[test]
fn mounted_volume_view_uses_native_reports() {
    use agg_gui::{ui_thread, widget::find_widget_screen_rect, Framebuffer, GfxCtx, Size};
    use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page, ThemeChoice};
    if std::env::var_os("TASKMANAGER_CHECK_REPORTS").is_none() {
        return;
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let fonts = install_theme_and_fonts(1.).unwrap();
    let state = AppState::new();
    let (_, svc) = crate::platform::native_platform();
    state.set_services(Arc::new(svc));
    state.set_theme(ThemeChoice::Dark);
    state.set_page(Page::DiskSpace);
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    let start = Instant::now();
    loop {
        ui_thread::invoke_pending_actions();
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        if find_widget_screen_rect(app.root(), "disk-start").is_some() {
            for id in [
                "disk-folder",
                "volume-card-0",
                "disk-volume",
                "Scan Downloads",
            ] {
                let b = find_widget_screen_rect(app.root(), id).unwrap();
                assert!(
                    b.width > 20. && b.height > 10. && b.x + b.width <= 1100. && b.y > 36.,
                    "{id}: {b:?}"
                );
            }
            if let Some(path) = std::env::var_os("TASKMANAGER_VOLUME_PREVIEW") {
                std::fs::write(
                    path,
                    agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
                )
                .unwrap();
            }
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no mounted volume"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    ui_thread::unbind_current_thread();
}

#[cfg(test)]
#[test]
fn selected_folder_job_reports_progress_and_returns_exact_root() {
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    fs::write(root.join("file.txt"), "sample").unwrap();
    let job = start(Target::Root(root.clone())).unwrap();
    let mut saw_progress = false;
    loop {
        match job.updates.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Progress { .. } => saw_progress = true,
            Event::Done(scan) => {
                assert!(saw_progress);
                assert!(matches!(scan.target, Target::Root(path) if path == root));
                assert_eq!(scan.report.file_sizes, [6]);
                break;
            }
            _ => panic!("folder scan failed"),
        }
    }
    agg_gui::ui_thread::unbind_current_thread();
}
