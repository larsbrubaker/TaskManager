//! Energy, sensor and fan histories should use spare vertical space without
//! moving the controls or crowding the readings below the plot.
mod common;
use agg_gui::{clock, ui_thread, Framebuffer, GfxCtx, Size};
use common::Harness;
use taskmanager_core::{settings::Motion, AppState, SeriesId, ThemeChoice};

#[test]
fn histories_grow_in_place_in_both_themes() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        let state = AppState::new();
        state.start_interactive_demo();
        state.edit_settings(|s| {
            s.theme = theme;
            s.motion = Motion::Off;
        });
        state.show_performance(SeriesId::SystemPower);
        let mut h = Harness::with_state(state.clone());
        for (device, name, control) in [
            (SeriesId::SystemPower, "energy", "energy-note"),
            (SeriesId::Hotspot, "hotspot", "thermal-card-cpu/die-2"),
            (
                SeriesId::Sensor("cpu/die-2".into()),
                "temperature",
                "thermal-overview",
            ),
            (
                SeriesId::Sensor("system/fan-0".into()),
                "fan",
                "thermal-overview",
            ),
        ] {
            state.show_performance(device);
            let plot = if name == "energy" {
                "energy-plot"
            } else {
                "thermal-plot"
            };
            let mut heights = Vec::new();
            for height in [700, 791, 1050, 700] {
                h.size = Size::new(1242., height as f64);
                h.frame();
                let r = h.rect(plot);
                let button = h.rect(control);
                assert!(r.y > 130.);
                assert!(button.y > 36. && button.y + button.height <= height as f64);
                heights.push(r.height);
                if height != 791 && std::env::var_os("TASKMANAGER_SENSOR_LAYOUT").is_none() {
                    continue;
                }
                let mut fb = Framebuffer::new(1242, height);
                h.app.paint(&mut GfxCtx::new(&mut fb));
                let pixels = fb.pixels_flipped();
                // Sample the plot interior, avoiding axis labels and the legend.
                let row = (height as f64 - r.y - r.height / 2.) as usize;
                let start = (row * 1242 + r.x as usize) * 4;
                let bright = pixels[start..start + r.width as usize * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[1] > 150)
                    .count();
                assert_eq!(
                    bright > r.width as usize / 2,
                    theme == ThemeChoice::Light,
                    "{name}"
                );
                if let Some(dir) = std::env::var_os("TASKMANAGER_SENSOR_LAYOUT") {
                    std::fs::write(
                        std::path::PathBuf::from(dir)
                            .join(format!("{}-{name}-{height}.png", theme.key())),
                        agg_gui::screenshot::encode_png_rgba(&pixels, 1242, height).unwrap(),
                    )
                    .unwrap();
                }
            }
            assert_eq!(heights[0], heights[3]);
            assert!(heights[2] > heights[0] + 100., "{name} {heights:?}");
        }
    }
}
