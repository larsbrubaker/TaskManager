//! Drive the native benchmark page, then encode the recorded frames.
#[path = "../../src/cpu_benchmark.rs"]
mod cpu_benchmark;
#[path = "../../src/disk_benchmark.rs"]
mod disk_benchmark;
#[path = "../../src/download_benchmark.rs"]
mod download_benchmark;
#[path = "../../src/gpu_benchmark.rs"]
mod gpu_benchmark;
use agg_gui::{
    screenshot::encode_png_rgba,
    ui_thread,
    widget::{find_widget_by_id, find_widget_screen_rect},
    App, Framebuffer, GfxCtx, Label, Modifiers, MouseButton, Size,
};
use std::time::{Duration, Instant};
use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page, ThemeChoice};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SIZE: Size = Size {
    width: 1100.,
    height: 700.,
};
fn click(app: &mut App, id: &str) -> Result<()> {
    let r = find_widget_screen_rect(app.root(), id).ok_or_else(|| format!("Missing {id}"))?;
    let x = r.x + r.width / 2.;
    let y = SIZE.height - r.y - r.height / 2.;
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    app.layout(SIZE);
    Ok(())
}
fn text(app: &App, id: &str) -> Result<String> {
    Ok(find_widget_by_id(app.root(), id)
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<Label>())
        .ok_or_else(|| format!("Missing {id}"))?
        .text_str()
        .to_owned())
}
mod capture;
use capture::Capture;

pub fn run(output: &str, modes: &[(usize, &str)], url: Option<&str>) -> Result<()> {
    ui_thread::mark_current_thread_as_ui_thread();
    let fonts = install_theme_and_fonts(1.)?;
    let state = AppState::new();
    state.set_theme(ThemeChoice::Dark);
    state.set_cpu_job(cpu_benchmark::start);
    state.set_disk_job(disk_benchmark::start);
    state.set_download_job(download_benchmark::start);
    state.set_gpu_job(gpu_benchmark::start);
    state.set_page(Page::Benchmarks);
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    app.layout(SIZE);
    app.paint(&mut GfxCtx::new(&mut fb));
    let animate = std::env::args().any(|s| s == "--animation");
    for &(mode, name) in modes {
        click(&mut app, &format!("bench-mode-{mode}"))?;
        if let Some(url) = url {
            click(&mut app, "bench-url")?;
            app.on_text_input(url);
            app.layout(SIZE);
        }
        let mut capture = (animate && Some(&(mode, name)) == modes.last()).then(Capture::default);
        if let Some(c) = &mut capture {
            app.paint(&mut GfxCtx::new(&mut fb));
            c.sample(&fb);
        }
        click(&mut app, "bench-start")?;
        app.on_mouse_move(700., 20.);
        let start = Instant::now();
        let mut complete = None;
        loop {
            ui_thread::invoke_pending_actions();
            app.layout(SIZE);
            app.paint(&mut GfxCtx::new(&mut fb));
            if let Some(c) = &mut capture {
                c.sample(&fb);
            }
            match text(&app, "bench-status")?.as_str() {
                "Complete" => {
                    if complete.get_or_insert_with(Instant::now).elapsed()
                        > Duration::from_millis(700)
                    {
                        break;
                    }
                }
                "Connecting" | "Downloading" | "Writing" | "Reading" | "Preparing"
                | "Measuring" => {}
                _ => return Err(text(&app, "bench-description")?.into()),
            }
            if start.elapsed() > Duration::from_secs(60) {
                return Err("Benchmark timed out".into());
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        std::fs::write(
            format!("target/{output}-{name}.png"),
            encode_png_rgba(&fb.pixels_flipped(), 1100, 700)?,
        )?;
        println!(
            "{} · {}",
            text(&app, "bench-name-0")?,
            text(&app, "bench-result-0")?
        );
        println!("{name} completed and settled in {:?}", start.elapsed());
        if std::env::args().any(|arg| arg == "--compact") {
            let mut compact = Framebuffer::new(800, 600);
            app.layout(Size::new(800., 600.));
            app.paint(&mut GfxCtx::new(&mut compact));
            std::fs::write(
                format!("target/{output}-{name}-compact.png"),
                encode_png_rgba(&compact.pixels_flipped(), 800, 600)?,
            )?;
            app.layout(SIZE);
        }
        if let Some(c) = capture {
            c.save(output)?;
        }
    }
    Ok(())
}
