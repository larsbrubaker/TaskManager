//! Exercise the native worker and Summary together without enumerating running apps.
use super::*;
use agg_gui::{ui_thread, widget::find_widget_screen_rect, Framebuffer, GfxCtx, Size};
use taskmanager_core::{
    build_app, install_theme_and_fonts, process::ProcessKind, settings::Motion, AppState,
    ProcessKey, ProcessTable, ThemeChoice,
};

#[cfg(target_os = "macos")]
#[test]
fn summary_replaces_the_finder_badge_without_waiting_for_another_sample() {
    // Headless sandboxes may return a transparent placeholder from AppKit.
    if std::env::var_os("TASKMANAGER_ARTWORK_PREVIEW").is_none()
        && std::env::var_os("TASKMANAGER_CHECK_ARTWORK").is_none()
    {
        return;
    }
    verify(
        "Finder",
        "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder",
    );
}

#[cfg(windows)]
#[test]
fn summary_replaces_the_badge_with_local_windows_artwork() {
    // Exercise the same resource lookup as an executable, without relying
    // on a particular application being installed or a visible desktop.
    let root = std::env::var("SystemRoot").unwrap();
    verify("Windows", &format!(r"{root}\System32\shell32.dll"));
}

pub(super) fn verify(name: &str, exe: &str) {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_services(std::sync::Arc::new(native_platform().1));
    state.set_theme(ThemeChoice::Dark);
    state.edit_settings(|s| s.motion = Motion::Off);
    let mut snapshot = Snapshot::new(Instant::now());
    snapshot.generation = 1;
    let mut row = ProcessRow::new(ProcessKey::new(42, 1), name);
    row.exe = Some(exe.into());
    row.kind = ProcessKind::Application;
    row.cpu_pct = Reading::Value(4.);
    snapshot.processes = Reading::Value(ProcessTable::new(vec![row]));
    state.ingest(snapshot.into());
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    let mut frame = || {
        ui_thread::invoke_pending_actions();
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        let r = find_widget_screen_rect(app.root(), "top-process-0").unwrap();
        assert!(r.height < 36., "one row stretched across the whole table");
        let pixels = fb.pixels_flipped();
        let y = (700. - r.y - r.height * 0.5) as usize;
        let x = r.x as usize;
        pixels
            .as_chunks::<{ 1100 * 4 }>()
            .0
            .iter()
            .skip(y - 8)
            .take(16)
            .flat_map(|line| line[x * 4..(x + r.width as usize) * 4].iter().copied())
            .collect::<Vec<_>>()
    };
    // Polling happens at layout, the first request during paint. With motion off
    // and the same snapshot, only the artwork in this row should change.
    let badge = frame();
    let start = Instant::now();
    loop {
        sleep(Duration::from_millis(25));
        let now = frame();
        let changed = now
            .as_chunks::<4>()
            .0
            .iter()
            .zip(badge.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        if changed > 64 {
            assert!(changed <= 18 * 18);
            let visible = now
                .as_chunks::<4>()
                .0
                .iter()
                .zip(badge.as_chunks::<4>().0.iter())
                .filter(|(a, b)| a != b && a[..3].iter().any(|c| *c > 128))
                .count();
            assert!(visible > 32, "{name} icon disappeared into the background");
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{name} badge never updated"
        );
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_ARTWORK_PREVIEW") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
}
