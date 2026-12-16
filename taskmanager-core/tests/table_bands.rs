//! Verify the painted table rhythm in both themes, including unused space.
mod common;
use agg_gui::{clock, Framebuffer, GfxCtx, Rect, Size, Widget};
use common::Harness;
use taskmanager_core::{Page, ThemeChoice};

fn table(w: &dyn Widget) -> Option<Rect> {
    let b = w.bounds();
    if w.type_name() == "Table" {
        return Some(b);
    }
    let mut child = w.children().iter().find_map(|c| table(c.as_ref()))?;
    child.x += b.x;
    child.y += b.y;
    Some(child)
}

#[test]
fn short_tables_continue_the_pattern_to_the_bottom() {
    let _time = clock::scoped_virtual(None);
    let mut h = Harness::new();
    h.state.start_interactive_demo();
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    for page in [
        Page::StartupApps,
        Page::Services,
        Page::Processes,
        Page::Users,
        Page::Connections,
        Page::Drivers,
    ] {
        h.state.set_page(page);
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            h.state.set_theme(theme);
            for (width, height) in [(800, 600), (1100, 700)] {
                h.size = Size::new(width as f64, height as f64);
                h.frame();
                h.frame();
                let b = table(h.app.root()).unwrap();
                let mut fb = Framebuffer::new(width, height);
                h.app.paint(&mut GfxCtx::new(&mut fb));
                let image = fb.pixels_flipped();
                if let Some(dir) = std::env::var_os("TASKMANAGER_BAND_PREVIEW") {
                    std::fs::write(
                        std::path::Path::new(&dir).join(format!("{page:?}-{theme:?}-{width}.png")),
                        agg_gui::screenshot::encode_png_rgba(&image, width, height).unwrap(),
                    )
                    .unwrap();
                }
                let (header, pitch) = if matches!(page, Page::StartupApps | Page::Services) {
                    (35, 31)
                } else if matches!(page, Page::Connections | Page::Drivers) {
                    (35, 49)
                } else {
                    (33, 26)
                };
                let y = height as usize - (b.y + b.height) as usize + header;
                let pixel = |x: usize, dy: usize| {
                    let i = 4 * ((y + dy) * width as usize + b.x as usize + x);
                    &image[i..i + 3]
                };
                let n = (b.height as usize - header) / pitch;
                let last = (n - 1) * pitch;
                let a = pixel(5, last + pitch / 2);
                let b = pixel(5, last - pitch + pitch / 2);
                assert_ne!(a, b, "{page:?} {theme:?} {width}");
                assert_ne!(
                    pixel(0, last),
                    a,
                    "square row on {page:?} {theme:?} {width}"
                );
            }
        }
    }
}

#[test]
fn startup_counts_and_captions_fit_beside_the_sidebar() {
    use taskmanager_core::language::Language;
    let _time = clock::scoped_virtual(None);
    let mut h = Harness::new();
    h.state.start_interactive_demo();
    h.size = Size::new(800., 600.);
    h.state.set_page(Page::StartupApps);
    for lang in [Language::English, Language::Spanish] {
        h.state.edit_settings(|s| {
            s.language = lang;
            s.motion = taskmanager_core::settings::Motion::Off;
        });
        h.frame();
        h.frame();
        for id in (0..=4)
            .map(|i| format!("inventory-caption-{i}"))
            .chain(["inventory-count".into()])
        {
            assert_eq!(
                h.property(&id, "ellipsis_active"),
                "false",
                "{id} in {lang:?}"
            );
        }
    }
}
