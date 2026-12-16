//! Drive the real navigation controls on a paced offscreen GPU target.
//! Includes layout and GPU submission. Readback and PNG writing are untimed.
use agg_gui::{
    clock, screenshot::encode_png_rgba, ui_thread, widget::find_widget_screen_rect, App, Color,
    Modifiers, MouseButton, Size,
};
use agg_gui_wgpu::{HeadlessFrame, HeadlessGpu};
use std::{
    fs,
    time::{Duration, Instant},
};
use taskmanager_core::{
    build_app, install_theme_and_fonts,
    ui::chrome::{nav_row_id, SETTINGS_BUTTON_ID},
    AppState, Page, ThemeChoice,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const WIDTH: u32 = 1100;
const HEIGHT: u32 = 700;

fn press(app: &mut App, id: &str) -> Result<()> {
    let r = find_widget_screen_rect(app.root(), id).ok_or_else(|| format!("Missing {id}"))?;
    let scale = agg_gui::device_scale();
    let x = (r.x + r.width / 2.) * scale;
    let y = (f64::from(HEIGHT) - r.y - r.height / 2.) * scale;
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_move(0., 0.);
    Ok(())
}

fn draw(app: &mut App, state: &AppState, target: &mut HeadlessFrame) -> Result<f64> {
    Ok(timed_frame(app, state, target)?.total)
}

#[derive(Default)]
struct Timing {
    sample: f64,
    layout: f64,
    paint: f64,
    total: f64,
}

fn timed_frame(app: &mut App, state: &AppState, target: &mut HeadlessFrame) -> Result<Timing> {
    let start = Instant::now();
    ui_thread::invoke_pending_actions();
    state.tick_demo();
    let sampled = Instant::now();
    let (w, h) = target.size();
    app.layout(Size::new(w.into(), h.into()));
    let laid_out = Instant::now();
    let mut painted = laid_out;
    target.try_render(Color::transparent(), |ctx| {
        ctx.set_lcd_mode(agg_gui::font_settings::lcd_enabled());
        app.paint(ctx);
        painted = Instant::now();
    })?;
    Ok(Timing {
        sample: (sampled - start).as_secs_f64() * 1000.,
        layout: (laid_out - sampled).as_secs_f64() * 1000.,
        paint: (painted - laid_out).as_secs_f64() * 1000.,
        total: start.elapsed().as_secs_f64() * 1000.,
    })
}

// Exercise just the first frame after each real navigation event. Alternating
// half-second steps includes both sample boundaries and intervening frames.
fn switches(app: &mut App, state: &AppState, target: &mut HeadlessFrame) -> Result<()> {
    draw(app, state, target)?;
    let pages = [Page::Summary, Page::Performance, Page::Settings];
    let mut stats = pages.map(|_| Vec::new());
    for _ in 0..40 {
        for (page, times) in pages.into_iter().zip(&mut stats) {
            clock::advance(Duration::from_millis(500));
            navigate(app, state, page)?;
            times.push(timed_frame(app, state, target)?);
        }
    }
    target.read_rgba()?;
    for (page, times) in pages.into_iter().zip(stats) {
        report_phases(page, &times);
    }
    Ok(())
}

fn navigate(app: &mut App, state: &AppState, page: Page) -> Result<()> {
    let id = if page == Page::Settings {
        SETTINGS_BUTTON_ID.to_string()
    } else {
        nav_row_id(page.id())
    };
    press(app, &id)?;
    assert_eq!(state.page(), page);
    Ok(())
}

fn report_phases(page: Page, times: &[Timing]) {
    let mean = |get: fn(&Timing) -> f64| times.iter().map(get).sum::<f64>() / times.len() as f64;
    println!(
        "{page:?}: sample {:.2}, layout {:.2}, paint {:.2}, submit + pacing {:.2} ms",
        mean(|t| t.sample),
        mean(|t| t.layout),
        mean(|t| t.paint),
        mean(|t| t.total - t.paint - t.layout - t.sample)
    );
    report(
        page.id(),
        &mut times.iter().map(|t| t.total).collect::<Vec<_>>(),
    );
}

fn report(name: &str, times: &mut [f64]) {
    let first = times[0];
    times.sort_by(f64::total_cmp);
    println!(
        "{name:20} first {first:6.2} ms   mean {:6.2} ms   p95 {:6.2} ms",
        times.iter().sum::<f64>() / times.len() as f64,
        times[times.len() * 95 / 100]
    );
}

// Read back only between timed frames. The map must actually move on the
// GPU, then return to its original pixels without shifting the search field.
fn drawer(
    app: &mut App,
    state: &AppState,
    target: &mut HeadlessFrame,
    original: &[u8],
    scale: usize,
    directory: &str,
) -> Result<()> {
    let rect = |app: &App, id| {
        find_widget_screen_rect(app.root(), id).ok_or_else(|| format!("Missing {id}"))
    };
    let field = rect(app, "inventory-search")?;
    let map = rect(app, "disk-map")?;
    let stride = WIDTH as usize * scale * 4;
    let top = (f64::from(HEIGHT) - map.y - map.height).ceil() as usize * scale;
    let left = map.x.ceil() as usize * scale * 4;
    let right = (map.x + map.width).floor() as usize * scale * 4;
    let changed = |pixels: &[u8]| {
        pixels
            .chunks_exact(stride)
            .zip(original.chunks_exact(stride))
            .skip(top)
            .take(map.height.floor() as usize * scale)
            .filter(|(a, b)| a[left..right] != b[left..right])
            .count()
    };
    let mut times = Vec::new();
    press(app, "disk-expand")?;
    for frame in 0..24 {
        if frame == 6 {
            let moving = target.read_rgba()?;
            assert!(rect(app, "disk-map")?.height < map.height);
            assert!(changed(&moving) > 30 * scale, "stationary disk map");
            fs::write(
                format!("{directory}/drawer.png"),
                encode_png_rgba(&moving, WIDTH * scale as u32, HEIGHT * scale as u32)?,
            )?;
            press(app, "disk-expand")?;
        }
        times.push(draw(app, state, target)?);
        assert_eq!(rect(app, "inventory-search")?, field);
        clock::advance(Duration::from_nanos(16_666_667));
    }
    assert_eq!(rect(app, "disk-map")?, map);
    assert_eq!(changed(&target.read_rgba()?), 0, "disk map did not return");
    report("drawer reversal", &mut times);
    Ok(())
}

// A repeatable high-core-count workload, independent of the host topology.
// Time sample rebuilds separately from the following six animation frames.
// Each new sample changes the readouts while the viewport stays fixed.
fn many_cores(fonts: &taskmanager_core::Fonts, target: &mut HeadlessFrame) -> Result<()> {
    use std::sync::Arc;
    use taskmanager_core::{telemetry::CoreSample, MachineInfo, Reading, Snapshot};
    const COUNT: usize = 128;
    let state = AppState::new();
    let mut machine = MachineInfo::default();
    machine.cpu.logical_cores = COUNT;
    machine.cpu.brand = Reading::Value("128 CPU benchmark".into());
    state.start_native(Arc::new(machine));
    let bursty = std::env::args().any(|arg| arg == "--bursty");
    let sample = |generation: u64| {
        clock::advance(Duration::from_secs(1));
        let mut data = Snapshot::new(clock::now());
        data.generation = generation;
        data.cpu.per_cpu = (0..COUNT)
            .map(|index| {
                // Mix idle cores with gently varying loads, abrupt spikes and
                // busy threads. Keep the same sequence across GPU runs.
                let phase = generation + index as u64 * 31;
                let usage = if bursty {
                    match index % 4 {
                        0 => 0.,
                        1 => 15. + 12. * (phase as f32 * 0.12).sin(),
                        2 if phase % 13 < 2 => 100.,
                        2 => (phase % 7) as f32,
                        _ => ((phase * 7919 % 997) % 100) as f32,
                    }
                } else {
                    ((generation * 17 + index as u64 * 31) % 997) as f32 / 10.
                };
                CoreSample {
                    util_pct: Reading::Value(usage),
                    kernel_pct: Reading::Value(usage * 0.2),
                }
            })
            .collect();
        let sum = data
            .cpu
            .per_cpu
            .iter()
            .filter_map(|c| c.util_pct.value())
            .sum::<f32>();
        data.cpu.total_pct = Reading::Value(sum / COUNT as f32);
        data.cpu.kernel_pct = data.cpu.total_pct.map(|v| v * 0.2);
        state.ingest(Arc::new(data));
    };
    for generation in 1..=60 {
        sample(generation);
    }
    state.set_page(Page::Performance);
    let mut app = build_app(&state, fonts);
    draw(&mut app, &state, target)?;
    find_widget_screen_rect(app.root(), "core-0-plot").ok_or("missing default CPU grid")?;
    let frames = std::env::var_os("TASKMANAGER_GRID_FRAMES").map(std::path::PathBuf::from);
    let next = 81 + u64::from(frames.is_some());
    for (page, start) in [(Page::Performance, 61), (Page::Processor, next)] {
        if page == Page::Processor {
            navigate(&mut app, &state, page)?;
        }
        let mut samples = Vec::new();
        let mut slides = Vec::new();
        for generation in start..start + 20 {
            sample(generation);
            samples.push(timed_frame(&mut app, &state, target)?);
            for _ in 0..6 {
                clock::advance(Duration::from_nanos(16_666_667));
                slides.push(draw(&mut app, &state, target)?);
            }
        }
        let last = find_widget_screen_rect(app.root(), "core-127").ok_or("missing last CPU")?;
        assert!(last.y < 0.);
        target.read_rgba()?;
        if let Some(dir) = &frames {
            // A separate sample keeps readbacks out of the timing loop.
            fs::create_dir_all(dir)?;
            let (width, height) = target.size();
            sample(start + 20);
            for frame in 0..=60 {
                draw(&mut app, &state, target)?;
                if matches!(frame, 0 | 1 | 5 | 13 | 23 | 45 | 59 | 60) {
                    let path = dir.join(format!("{}-{frame}.png", page.id()));
                    fs::write(path, encode_png_rgba(&target.read_rgba()?, width, height)?)?;
                }
                clock::advance(Duration::from_nanos(16_666_667));
            }
        }
        report_phases(page, &samples);
        report("intervening frames", &mut slides);
    }
    Ok(())
}

fn main() -> Result<()> {
    ui_thread::mark_current_thread_as_ui_thread();
    let _clock = clock::scoped_virtual(None);
    let gpu = HeadlessGpu::shared()?;
    println!(
        "{} ({:?})",
        gpu.adapter_info().name,
        gpu.adapter_info().backend
    );
    let scale = if std::env::args().any(|arg| arg == "--2x") {
        2
    } else {
        1
    };
    let (width, height) = (WIDTH * scale, HEIGHT * scale);
    let mut target = HeadlessFrame::new(gpu, width, height);
    let fonts = install_theme_and_fonts(scale.into())?.with_shared_text_cache();
    if std::env::args().any(|arg| arg == "--many-cores") {
        return many_cores(&fonts, &mut target);
    }
    let stride = width as usize * 4;
    let scale = scale as usize;
    let suffix = if scale == 2 { "-2x" } else { "" };
    let state = AppState::new();
    state.enable_desktop(None);
    state.start_interactive_demo();
    state.set_page(Page::Settings);
    let mut app = build_app(&state, &fonts);
    if std::env::args().any(|arg| arg == "--switches") {
        return switches(&mut app, &state, &mut target);
    }
    let mut all = Vec::new();
    for (label, theme) in [("dark", ThemeChoice::Dark), ("light", ThemeChoice::Light)] {
        println!("{label}");
        state.set_theme(theme);
        let directory = format!("target/gpu-pages/{label}{suffix}");
        fs::create_dir_all(&directory)?;
        clock::advance(Duration::from_secs(1));
        draw(&mut app, &state, &mut target)?;
        let mut previous = target.read_rgba()?;
        for page in Page::ALL {
            navigate(&mut app, &state, page)?;
            let mut times = Vec::with_capacity(30);
            for _ in 0..30 {
                times.push(draw(&mut app, &state, &mut target)?);
                clock::advance(Duration::from_nanos(16_666_667));
            }
            all.extend_from_slice(&times);
            report(page.id(), &mut times);
            let pixels = target.read_rgba()?;
            // Ignore the chrome. A changing sidebar alone is not a page switch.
            let changed = pixels
                .chunks_exact(stride)
                .zip(previous.chunks_exact(stride))
                .skip(90 * scale)
                .take(540 * scale)
                .filter(|(a, b)| a[250 * scale * 4..] != b[250 * scale * 4..])
                .count();
            assert!(changed > 30, "no content change on {page:?}");
            fs::write(
                format!("{directory}/{}.png", page.id()),
                encode_png_rgba(&pixels, width, height)?,
            )?;
            if page == Page::DiskSpace {
                drawer(&mut app, &state, &mut target, &pixels, scale, &directory)?;
            }
            previous = pixels;
        }
        // Reverse an active jump while preserving the mounted controls.
        let y = |app: &App| find_widget_screen_rect(app.root(), "pref-theme").unwrap().y;
        let origin = y(&app);
        // Compare the Appearance button itself, away from the live graph.
        let r = find_widget_screen_rect(app.root(), "jump-appearance").unwrap();
        let top = (f64::from(HEIGHT) - r.y - r.height) as usize * scale;
        let left = r.x as usize * scale * 4;
        let right = left + r.width as usize * scale * 4;
        let changed = |pixels: &[u8]| {
            pixels
                .chunks_exact(stride)
                .zip(previous.chunks_exact(stride))
                .skip(top)
                .take(r.height as usize * scale)
                .filter(|(a, b)| a[left..right] != b[left..right])
                .count()
        };
        press(&mut app, "jump-desktop")?;
        for frame in 0..30 {
            if frame == 6 {
                assert!(y(&app) > origin + 1.);
                let moving = target.read_rgba()?;
                assert!(changed(&moving) > 5, "stationary section highlight");
                fs::write(
                    format!("{directory}/reversal.png"),
                    encode_png_rgba(&moving, width, height)?,
                )?;
                press(&mut app, "jump-appearance")?;
            }
            all.push(draw(&mut app, &state, &mut target)?);
            clock::advance(Duration::from_nanos(16_666_667));
        }
        assert!((y(&app) - origin).abs() < 1.);
        assert_eq!(changed(&target.read_rgba()?), 0, "highlight did not return");
    }
    report("All frames", &mut all);
    Ok(())
}
