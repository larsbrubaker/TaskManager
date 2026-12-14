//! Render a minute of the seeded demo through the production widget tree.
//! Run with cargo run -p taskmanager-core --example summary.

use agg_gui::{clock, screenshot::encode_png_rgba, ui_thread, Framebuffer, GfxCtx, Size};
use std::time::Duration;
use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page, SeriesId, ThemeChoice};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ui_thread::mark_current_thread_as_ui_thread();
    let _clock = clock::scoped_virtual(None);
    let fonts = install_theme_and_fonts(1.0)?;
    let state = AppState::new();
    state.start_demo();
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        ui_thread::invoke_pending_actions();
        state.tick_demo();
    }
    std::fs::create_dir_all("target/summary")?;
    for (theme, width, height) in [
        (ThemeChoice::Light, 1242, 791),
        (ThemeChoice::Dark, 1100, 700),
    ] {
        state.set_theme(theme);
        for (view, device) in [
            ("", None),
            ("-processes", None),
            ("-system", None),
            ("-settings", None),
            ("-settings-mono", None),
            ("-benchmarks", None),
            ("-result", None),
            ("-space", None),
            ("-treemap", None),
            ("-scan", None),
            ("-drivers", None),
            ("-apps", None),
            ("-connections", None),
            ("-recorder", None),
            ("-replay", None),
            ("-power", None),
            ("-services", None),
            ("-startup", None),
            ("-processor", None),
            ("-users", None),
            ("-cpu", Some(SeriesId::CpuTotal)),
            ("-memory", Some(SeriesId::MemoryUsed)),
            ("-network", Some(SeriesId::NetRx("en0".into()))),
        ] {
            if matches!(view, "-settings-mono" | "-benchmarks") {
                use taskmanager_core::settings::{DisplayFont, Spacing};
                state.edit_settings(|p| {
                    let mono = view == "-settings-mono";
                    p.display_font = if mono {
                        DisplayFont::CascadiaCode
                    } else {
                        DisplayFont::default()
                    };
                    p.spacing = if mono { Spacing::Px8 } else { Spacing::Fit };
                });
            }
            if view == "-processes" {
                let data = state.telemetry().ok_or("missing telemetry")?;
                let table = data
                    .latest()
                    .and_then(|s| s.processes.value())
                    .ok_or("missing process table")?;
                let key = table.top_by_cpu(1).first().ok_or("no processes")?.key;
                state.show_process(key);
            } else if let Some(id) = device {
                state.show_performance(id);
            } else {
                state.set_page(match view {
                    "-system" => Page::SystemInfo,
                    "-settings" | "-settings-mono" => Page::Settings,
                    "-benchmarks" | "-result" => Page::Benchmarks,
                    "-space" | "-treemap" | "-scan" => Page::DiskSpace,
                    "-drivers" => Page::Drivers,
                    "-apps" => Page::InstalledApps,
                    "-connections" => Page::Connections,
                    "-recorder" | "-replay" => Page::Recorder,
                    "-power" => Page::PowerFreq,
                    "-services" => Page::Services,
                    "-startup" => Page::StartupApps,
                    "-processor" => Page::Processor,
                    "-users" => Page::Users,
                    _ => Page::Summary,
                });
            }
            let mut app = build_app(&state, &fonts);
            app.layout(Size::new(width.into(), height.into()));
            let mut fb = Framebuffer::new(width, height);
            app.paint(&mut GfxCtx::new(&mut fb));
            let click =
                |app: &mut agg_gui::App, button: &str| -> Result<(), Box<dyn std::error::Error>> {
                    use agg_gui::{widget::find_widget_screen_rect, Modifiers, MouseButton};
                    let r = find_widget_screen_rect(app.root(), button)
                        .ok_or("missing action button")?;
                    let (x, y) = (r.x + r.width * 0.5, height as f64 - r.y - r.height * 0.5);
                    app.on_mouse_move(x, y);
                    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
                    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
                    app.layout(Size::new(width.into(), height.into()));
                    Ok(())
                };
            match view {
                "-space" if theme == ThemeChoice::Dark => click(&mut app, "disk-start")?,
                "-treemap" => {
                    use agg_gui::{Key, Modifiers};
                    click(&mut app, "disk-view")?;
                    app.on_key_down(Key::ArrowDown, Modifiers::default());
                    app.on_key_down(Key::Enter, Modifiers::default());
                    app.layout(Size::new(width.into(), height.into()));
                    clock::advance(Duration::from_millis(400));
                    app.layout(Size::new(width.into(), height.into()));
                    click(&mut app, "disk-expand")?;
                }
                "-scan" => click(&mut app, "Scan Downloads")?,
                "-result" => click(&mut app, "bench-start")?,
                "-replay" => {
                    state.tick_demo();
                    click(&mut app, "flight-record")?;
                    for _ in 0..60 {
                        clock::advance(Duration::from_secs(1));
                        ui_thread::invoke_pending_actions();
                        state.tick_demo();
                    }
                    app.layout(Size::new(width.into(), height.into()));
                    click(&mut app, "flight-record")?;
                }
                _ => {}
            }
            if view == "-result" {
                for _ in 0..65 {
                    clock::advance(Duration::from_millis(20));
                    app.layout(Size::new(width.into(), height.into()));
                    app.paint(&mut GfxCtx::new(&mut fb));
                }
            }
            clock::advance(Duration::from_millis(450));
            app.paint(&mut GfxCtx::new(&mut fb));
            std::fs::write(
                format!("target/summary/{}{view}.png", theme.key()),
                encode_png_rgba(&fb.pixels_flipped(), width, height)?,
            )?;
            if view == "-replay" {
                click(&mut app, "status-live")?;
            }
        }
    }
    Ok(())
}
