//! Check the actual Settings preview surface across live theme changes.
//! Keep the selected source and scroll position while rebuilding its palette.
mod common;
use agg_gui::{clock, ui_thread, Framebuffer, GfxCtx};
use common::Harness;
use taskmanager_core::{settings::Motion, AppState, Page, ThemeChoice};

#[test]
fn graph_previews_follow_live_theme_changes_in_place() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| {
        s.theme = ThemeChoice::Dark;
        s.motion = Motion::Off;
    });
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.click("jump-graphs");
    for (plot, reading) in [
        ("cpu", "settings-cpu"),
        ("gpu", "settings-gpu"),
        ("npu", "settings-npu"),
        ("memory", "settings-memory"),
        ("disk", "settings-read"),
        ("network", "settings-receive"),
        ("energy", "settings-watts"),
        ("thermals", "settings-hotspot"),
    ] {
        h.click(&format!("preview-{plot}"));
        let bounds = h.rect("settings-preview-graph");
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            state.toggle_theme();
            h.frame();
            assert_eq!(state.theme(), theme);
            assert!(h.visible(reading), "{plot} lost its reading");
            assert_eq!(h.rect("settings-preview-graph"), bounds, "{plot}");
            let mut fb = Framebuffer::new(1242, 791);
            h.app.paint(&mut GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            let y = (791. - bounds.y - bounds.height * 0.5) as usize;
            let start = (y * 1242 + bounds.x as usize) * 4;
            let row = &pixels[start..start + bounds.width as usize * 4];
            let bright = row.as_chunks::<4>().0.iter().filter(|p| p[1] > 150).count();
            assert_eq!(
                bright > bounds.width as usize / 2,
                theme == ThemeChoice::Light,
                "{plot}"
            );
            if let Some(dir) = std::env::var_os("TASKMANAGER_PREVIEW_THEME") {
                let path = std::path::PathBuf::from(dir)
                    .join(format!("preview-{plot}-{}.png", theme.key()));
                std::fs::write(
                    path,
                    agg_gui::screenshot::encode_png_rgba(&pixels, 1242, 791).unwrap(),
                )
                .unwrap();
            }
        }
    }
}
