//! Desktop preferences in the software renderer. No OS hooks or saved preferences.
use agg_gui::{clock, screenshot::encode_png_rgba, ui_thread, Framebuffer, GfxCtx, Size};
use std::time::Duration;
use taskmanager_core::{
    build_app, install_theme_and_fonts, settings::MeterIcon, AppState, Page, ThemeChoice,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ui_thread::mark_current_thread_as_ui_thread();
    let _clock = clock::scoped_virtual(None);
    let fonts = install_theme_and_fonts(1.)?;
    std::fs::create_dir_all("target/summary")?;
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        for section in ["graphs", "desktop", "updates"] {
            let state = AppState::new();
            state.enable_desktop(None);
            if section == "updates" {
                state.enable_updates(|| Err("Offline preview".into()), |_| Ok(()));
            }
            state.start_interactive_demo();
            state.set_page(Page::Settings);
            state.edit_settings(|p| {
                p.theme = theme;
                if section == "graphs" {
                    p.compress = true;
                    p.colored = theme == ThemeChoice::Dark;
                    p.dashed = true;
                }
                p.tray = MeterIcon::All;
                p.live_icon = MeterIcon::CpuGpu;
                p.hide_on_close = true;
            });
            if section == "graphs" {
                for _ in 0..225 {
                    clock::advance(Duration::from_secs(1));
                    state.tick_demo();
                }
            }
            let mut app = build_app(&state, &fonts);
            let size = Size::new(1100., 750.);
            let mut fb = Framebuffer::new(1100, 750);
            app.layout(size);
            app.paint(&mut GfxCtx::new(&mut fb));
            let id = format!("jump-{section}");
            let target = agg_gui::widget::find_widget_screen_rect(app.root(), &id)
                .ok_or("missing settings section")?;
            let (x, y) = (
                target.x + target.width / 2.,
                size.height - target.y - target.height / 2.,
            );
            app.on_mouse_move(x, y);
            app.on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
            app.on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
            app.on_mouse_move(0., 0.);
            app.layout(size);
            app.paint(&mut GfxCtx::new(&mut fb));
            clock::advance(Duration::from_secs(1));
            ui_thread::invoke_pending_actions();
            state.tick_demo();
            app.layout(size);
            app.paint(&mut GfxCtx::new(&mut fb));
            std::fs::write(
                format!("target/summary/{}-{section}.png", theme.key()),
                encode_png_rgba(&fb.pixels_flipped(), 1100, 750)?,
            )?;
        }
    }
    Ok(())
}
