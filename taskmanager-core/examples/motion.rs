//! Exercise the animated recorder or disk map (--disk) or sidebar (--nav) with a virtual 60 Hz clock. Timing excludes
//! PNG encoding and includes layout and software painting, with no real window.
//! Pass --frames to save individual frames or --animation for a looping PNG.
#[path = "motion/frames.rs"]
mod frames;
#[path = "motion/gpu_memory.rs"]
mod gpu_memory;
#[path = "motion/inventory.rs"]
mod inventory;
#[path = "motion/navigation.rs"]
mod navigation;
#[path = "motion/previews.rs"]
mod previews;
#[path = "motion/scenes.rs"]
mod scenes;
use agg_gui::{clock, screenshot::encode_png_rgba, ui_thread, Framebuffer, GfxCtx, Size};
use std::time::{Duration, Instant};
use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page, ThemeChoice};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (scene, memory_detail) = scenes::selection();
    let cooling = scene == "cooling";
    let system = scene == "system";
    let classes = scene == "classes";
    let storage = scene == "storage";
    let devices = scene == "devices" || storage;
    let device_scroll = scene == "device-scroll";
    let compressed = scene == "compressed";
    let benchmarks = scene == "benchmarks";
    let disk = scene == "disk";
    let filter = scene == "disk-filter";
    let list = scene == "disk-list";
    let sidebar = scene == "sidebar";
    let nav = scene == "nav";
    let pages = scene == "pages";
    let nav_settings = scene == "nav-settings";
    let power = scene == "power";
    let processes = scene == "processes";
    let groups = scene == "groups";
    let sessions = scene == "sessions";
    let users = scene == "users" || groups || sessions;
    let wakeups = scene == "wakeups";
    let faults = scene == "faults";
    let switches = scene == "switches";
    let messages = scene == "messages";
    let page_ins = scene == "page-ins";
    let calls = page_ins || messages || scene == "calls";
    let properties = scene == "properties" || calls;
    let row_selection = matches!(scene, "startup-selection" | "service-selection");
    let startup_filters = matches!(scene, "startup-filters" | "packaged");
    let startup = scene == "startup" || scene == "startup-selection" || startup_filters;
    let services = matches!(scene, "services" | "service-selection");
    let apps = scene == "apps";
    let selection = scene == "app-selection";
    let links = scene == "driver-links";
    let drivers = scene == "drivers" || links;
    let replay_end = scene == "replay-end";
    let fast_replay = scene == "fast-replay";
    let desktop = scene == "desktop";
    let sampling = scene == "sampling";
    let transfer_tabs = matches!(
        scene,
        "packet-size" | "request-size" | "disk-events" | "network-events"
    );
    let preview = scene == "preview";
    let settings = scene == "settings" || preview || sidebar;
    let floating = scene == "floating";
    let connections = scene == "connections";
    let last = if transfer_tabs
        || pages
        || desktop
        || fast_replay
        || replay_end
        || sampling
        || row_selection
        || preview
        || memory_detail
        || scene == "drops"
        || matches!(
            scene,
            "replay"
                | "correlate"
                | "paging"
                | "queue"
                | "cores"
                | "packets"
                | "iops"
                | "gpu"
                | "gpu-memory"
                | "npu"
        ) {
        59
    } else if nav_settings
        || benchmarks
        || list
        || filter
        || selection
        || connections
        || settings
        || apps
        || startup
        || services
        || drivers
    {
        32
    } else {
        22
    };
    let prefix = if scene == "recorder" {
        String::new()
    } else {
        format!("{scene}-")
    };
    let capture = std::env::args().any(|arg| arg == "--frames");
    let animate = std::env::args().any(|arg| arg == "--animation");
    if capture || animate {
        std::fs::create_dir_all("target/motion")?;
    }
    let previews = previews::STEPS;
    // Warm both rows before capturing the loop so the selection and dials wrap smoothly.
    let loop_start = if startup_filters || benchmarks {
        2
    } else if calls {
        1
    } else {
        0
    };
    let cpu_views = ["cpu-classes", "cpu-mode", "cpu-overall"];
    let loop_ticks = if pages {
        Page::ALL.len()
    } else if preview {
        previews.len()
    } else if faults || wakeups || desktop || scene == "network-events" {
        4
    } else if scene == "settings" || list {
        3
    } else if classes {
        cpu_views.len()
    } else {
        2
    };
    let mut frames = frames::Frames::default();
    let mut animation = if animate {
        let name = if nav { "navigation" } else { scene };
        let file = std::fs::File::create(format!("target/motion/{name}.png"))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 1100, 700);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        encoder.set_animated((last + 1) * loop_ticks as u32, 0)?;
        Some(encoder.write_header()?)
    } else {
        None
    };
    ui_thread::mark_current_thread_as_ui_thread();
    let _clock = clock::scoped_virtual(None);
    let fonts = install_theme_and_fonts(1.)?;
    let state = AppState::new();
    state.set_theme(ThemeChoice::Dark);
    if desktop || fast_replay || sampling {
        state.edit_settings(|p| p.interval = taskmanager_core::settings::SampleInterval::Half);
    }
    let mut sample = gpu_memory::start(&state, scene);
    if scene == "packaged" {
        state.set_services(std::sync::Arc::new(inventory::Packaged));
    }
    if std::env::args().any(|arg| arg == "--spanish") {
        state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    }
    if std::env::args().any(|arg| arg == "--mono") {
        state.edit_settings(|s| {
            s.display_font = taskmanager_core::settings::DisplayFont::CascadiaCode
        });
    }
    if floating {
        state.edit_settings(|p| p.floating_settings = true);
    }
    if desktop || settings || floating {
        state.enable_desktop(None);
        state.enable_updates(|| Err("Preview".into()), |_| Ok(()));
    }
    if desktop || scene == "settings" {
        use taskmanager_core::settings::MeterIcon;
        state.edit_settings(|s| {
            s.tray = MeterIcon::All;
            s.live_icon = MeterIcon::CpuGpu;
        });
    }
    if scene == "traffic" || preview {
        state.edit_settings(|s| {
            s.compress = true;
            s.dashed = true;
        });
    }
    if compressed {
        state.edit_settings(|s| s.compress = true);
    }
    state.set_page(if system {
        Page::SystemInfo
    } else if classes || devices || device_scroll {
        Page::Performance
    } else if compressed || floating || scene == "summary" {
        Page::Summary
    } else if scene == "processor" {
        Page::Processor
    } else if benchmarks {
        Page::Benchmarks
    } else if connections {
        Page::Connections
    } else if pages || desktop || settings || sampling {
        Page::Settings
    } else if drivers {
        Page::Drivers
    } else if apps || selection {
        Page::InstalledApps
    } else if services {
        Page::Services
    } else if startup {
        Page::StartupApps
    } else if processes || faults || switches {
        Page::Processes
    } else if users {
        Page::Users
    } else if power {
        Page::PowerFreq
    } else if disk || filter || list {
        Page::DiskSpace
    } else {
        Page::Recorder
    });
    let warmup = match scene {
        "compressed" | "traffic" | "preview" => 240,
        "desktop" => 962, // first CPU burst begins at 481.7 s, sampled twice a second
        "free-pages" => 480, // read-ahead rises with the disk burst at 482 s
        "queue" => 515,   // compare load averages just after a CPU burst
        "network" => 41,  // start near a burst in the seeded workload
        _ => 60,
    };
    for _ in 0..warmup {
        clock::advance(state.settings().interval.duration());
        ui_thread::invoke_pending_actions();
        sample();
    }
    if scene == "thermals" || cooling {
        state.show_performance(taskmanager_core::SeriesId::Hotspot);
    }
    if matches!(
        scene,
        "network" | "traffic" | "packets" | "drops" | "packet-size" | "network-events"
    ) {
        state.show_performance(taskmanager_core::SeriesId::NetRx("en0".into()));
    }
    if matches!(scene, "queue" | "cores") {
        state.show_performance(taskmanager_core::SeriesId::CpuTotal);
    }
    if scene == "npu" {
        state.show_performance(taskmanager_core::SeriesId::NpuActive("ane0".into()));
    }
    if matches!(scene, "gpu" | "gpu-memory") {
        state.show_performance(taskmanager_core::SeriesId::GpuUtil("gpu0".into()));
    }
    if matches!(scene, "iops" | "request-size" | "disk-events") {
        state.show_performance(taskmanager_core::SeriesId::DiskRead("disk0".into()));
    }
    if memory_detail || scene == "paging" {
        state.show_performance(taskmanager_core::SeriesId::MemoryUsed);
    }
    if scene == "energy" || wakeups {
        state.show_performance(taskmanager_core::SeriesId::SystemPower);
    }
    if properties {
        let key = state
            .telemetry()
            .and_then(|t| {
                t.latest()?
                    .processes
                    .value()?
                    .top_by_cpu(1)
                    .first()
                    .map(|p| p.key)
            })
            .ok_or("missing demo process")?;
        state.show_process(key);
    }
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    let mut times = vec![];
    let mut layout_time = Duration::ZERO;
    if replay_end || fast_replay || matches!(scene, "replay" | "correlate") {
        use agg_gui::{widget::find_widget_screen_rect, Key, Modifiers, MouseButton};
        // Drive the actual transport, including the rate menu and scrubber.
        let click = |app: &mut agg_gui::App,
                     id: &str,
                     fraction: f64|
         -> Result<(), Box<dyn std::error::Error>> {
            app.layout(Size::new(1100., 700.));
            let r = find_widget_screen_rect(app.root(), id).ok_or("missing recorder control")?;
            let (x, y) = (r.x + r.width * fraction, 700. - r.y - r.height / 2.);
            app.on_mouse_move(x, y);
            app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
            app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
            app.on_mouse_move(0., 0.);
            Ok(())
        };
        click(&mut app, "flight-record", 0.5)?;
        for _ in 0..if fast_replay { 180 } else { 90 } {
            clock::advance(state.settings().interval.duration());
            sample();
        }
        click(&mut app, "flight-record", 0.5)?;
        if replay_end || fast_replay || scene == "replay" {
            if replay_end {
                for _ in 0..4 {
                    click(&mut app, "flight-prev", 0.5)?;
                }
            } else {
                click(&mut app, "flight-scrub", 0.72)?;
            }
            click(&mut app, "flight-speed", 0.5)?;
            if fast_replay {
                app.on_key_down(Key::ArrowDown, Modifiers::default());
            }
            app.on_key_down(Key::ArrowDown, Modifiers::default());
            app.on_key_down(Key::Enter, Modifiers::default());
            click(&mut app, "flight-play", 0.5)?;
        } else {
            app.layout(Size::new(1100., 700.));
            app.paint(&mut GfxCtx::new(&mut fb));
        }
        clock::advance(if fast_replay {
            Duration::from_millis(125)
        } else {
            Duration::from_millis(500)
        });
    }
    if memory_detail || scene == "drops" {
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        app.on_mouse_move(780., 400.);
        app.on_mouse_wheel(
            780.,
            400.,
            match scene {
                "backing" => -16.,
                "page-lists" => -21.,
                "cache" => -26.,
                "free-pages" => -29.,
                "composition" => -225.,
                "drops" => -5.,
                "compressor" => -12.,
                _ => -10.,
            },
        );
        clock::advance(Duration::from_millis(500));
    }
    if desktop || preview || sampling || scene == "queue" {
        use agg_gui::{widget::find_widget_screen_rect, Modifiers, MouseButton};
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        let r = find_widget_screen_rect(
            app.root(),
            if desktop {
                "jump-desktop"
            } else if preview || sampling {
                "jump-graphs"
            } else {
                "cpu-overall"
            },
        )
        .ok_or("missing preview control")?;
        let (x, y) = (r.x + r.width / 2., 700. - r.y - r.height / 2.);
        app.on_mouse_move(x, y);
        app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
        app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        if desktop {
            app.on_mouse_move(0., 0.);
        }
        app.layout(Size::new(1100., 700.));
        clock::advance(Duration::from_millis(500));
    }
    if processes {
        use agg_gui::{widget::find_widget_screen_rect, Key, Modifiers, MouseButton};
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        let r =
            find_widget_screen_rect(app.root(), "process-view").ok_or("missing process view")?;
        let (x, y) = (r.x + r.width / 2., 700. - r.y - r.height / 2.);
        app.on_mouse_move(x, y);
        app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
        app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        app.layout(Size::new(1100., 700.));
        app.on_key_down(Key::ArrowDown, Modifiers::default());
        app.on_key_down(Key::Enter, Modifiers::default());
        clock::advance(Duration::from_secs(1));
    }
    if transfer_tabs || pages || nav || nav_settings || users || processes || device_scroll {
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        if users {
            clock::advance(Duration::from_secs(1));
        }
    }
    if benchmarks {
        // Fill history with the three actual portable measurements before
        // timing interaction. No disk, GPU or network jobs are registered.
        use agg_gui::{widget::find_widget_screen_rect, Modifiers, MouseButton};
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        let r = find_widget_screen_rect(app.root(), "bench-all").ok_or("missing score button")?;
        let (x, y) = (r.x + r.width / 2., 700. - r.y - r.height / 2.);
        app.on_mouse_move(x, y);
        app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
        app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        app.on_mouse_move(0., 0.);
        for _ in 0..3 * taskmanager_core::platform::benchmark::STEPS + 2 {
            clock::advance(Duration::from_millis(20));
            app.layout(Size::new(1100., 700.));
        }
        clock::advance(Duration::from_secs(1));
    }
    // Prime the selection before the first frame, so the loop travels
    // between two rows in both directions without an initial jump.
    if row_selection {
        inventory::select(&mut app, 0)?;
    }
    for tick in 0..5.max(loop_start + loop_ticks) {
        if transfer_tabs {
            let tabs: &[&str] = match scene {
                "disk-events" => &["transfer-disk-errors", "transfer-retries"],
                "network-events" => &[
                    "transfer-errors",
                    "transfer-drops",
                    "transfer-multicast",
                    "transfer-rates",
                ],
                _ => &["transfer-sizes", "transfer-rates"],
            };
            navigation::press(&mut app, tabs[tick % tabs.len()])?;
        }
        if groups || processes {
            use agg_gui::{widget::find_widget_screen_rect, Modifiers, MouseButton};
            let r =
                find_widget_screen_rect(app.root(), "process-table").ok_or("missing user table")?;
            let (x, y) = (r.x + 35., 700. - r.y - r.height + 49.);
            app.on_mouse_move(x, y);
            app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
            app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        }
        if row_selection {
            inventory::select(&mut app, if tick % 2 == 0 { 2 } else { 0 })?;
        } else if (startup && !startup_filters) || services || apps {
            // Exercise the real confirmation path only on the simulated machine.
            use agg_gui::{widget::find_widget_screen_rect, Modifiers, MouseButton};
            let (offset, button) = if apps {
                (
                    26.,
                    if tick % 2 == 0 {
                        "app-review"
                    } else {
                        "app-cancel"
                    },
                )
            } else if services {
                (265., "service-apply")
            } else {
                (36., "startup-apply")
            };
            for id in ["inventory-search", button] {
                app.layout(Size::new(1100., 700.));
                app.paint(&mut GfxCtx::new(&mut fb));
                let r = find_widget_screen_rect(app.root(), id)
                    .ok_or("missing confirmation control")?;
                let (x, y) = if id == "inventory-search" {
                    (r.x + offset, 700. - r.y + if apps { 116. } else { 158. })
                } else {
                    (r.x + r.width / 2., 700. - r.y - r.height / 2.)
                };
                app.on_mouse_move(x, y);
                app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
                app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
                app.on_mouse_move(0., 0.);
            }
        }
        if device_scroll {
            use taskmanager_core::SeriesId;
            state.show_performance(if tick % 2 == 0 {
                SeriesId::Sensor("system/fan-0".into())
            } else {
                SeriesId::CpuTotal
            });
        } else if benchmarks
            || sessions
            || startup_filters
            || cooling
            || system
            || classes
            || devices
            || list
            || filter
            || selection
            || wakeups
            || faults
            || switches
            || properties
            || drivers
            || connections
            || settings
            || desktop
            || floating
        {
            use agg_gui::{widget::find_widget_screen_rect, Modifiers, MouseButton};
            app.layout(Size::new(1100., 700.));
            app.paint(&mut GfxCtx::new(&mut fb));
            let id = if sessions {
                ["session-next", "session-prev"][tick % 2]
            } else if scene == "packaged" {
                ["inventory-filter-5", "inventory-filter-2"][tick % 2]
            } else if startup_filters {
                ["inventory-filter-1", "inventory-filter-2"][tick % 2]
            } else if cooling {
                if tick % 2 == 0 {
                    "open-cooling-system/fan-0"
                } else {
                    "thermal-overview"
                }
            } else if system {
                if tick % 2 == 0 {
                    "category-5"
                } else {
                    "category-0"
                }
            } else if classes {
                cpu_views[tick % cpu_views.len()]
            } else if storage {
                if tick % 2 == 0 {
                    "device-disk-disk0"
                } else {
                    "device-net-en0"
                }
            } else if devices {
                ["device-memory", "device-cpu"][tick % 2]
            } else if benchmarks {
                if tick % 2 == 0 {
                    "bench-review-1"
                } else {
                    "bench-review-0"
                }
            } else if list {
                "disk-expand"
            } else if filter {
                "disk-type-0"
            } else if selection {
                "inventory-search"
            } else if connections {
                if tick % 2 == 0 {
                    "connections-filter-1"
                } else {
                    "connections-filter-0"
                }
            } else if desktop {
                "pref-tray"
            } else if sidebar {
                "sidebar-toggle"
            } else if floating {
                "settings-button"
            } else if preview {
                previews[tick % previews.len()].0
            } else if settings {
                if tick % 2 == 0 {
                    "jump-desktop"
                } else {
                    "jump-appearance"
                }
            } else if wakeups || faults {
                navigation::ranking_button(wakeups, tick)
            } else if switches {
                "rank-context-toggle"
            } else if page_ins && tick > 0 {
                "property-page-ins-toggle"
            } else if messages && tick > 0 {
                ["property-write-toggle", "property-read-toggle"][tick % 2]
            } else if calls && tick > 0 {
                ["property-mach-toggle", "property-unix-toggle"][tick % 2]
            } else if properties {
                "process-properties"
            } else if links {
                "driver-linked-toggle"
            } else {
                "drivers-filter-0"
            };
            let r = find_widget_screen_rect(app.root(), id).ok_or("missing action button")?;
            let (x, y) = if selection {
                (
                    r.x + 142.,
                    700. - r.y + if tick % 2 == 0 { 158. } else { 116. },
                )
            } else if drivers && !links {
                (
                    r.x + 80.,
                    700. - r.y + if tick % 2 == 0 { 128. } else { 79. },
                )
            } else {
                (r.x + r.width / 2., 700. - r.y - r.height / 2.)
            };
            app.on_mouse_move(x, y);
            app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
            app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
            if matches!(id, "preview-device" | "preview-disk-metric" | "pref-tray") {
                app.layout(Size::new(1100., 700.));
                let steps: i32 = if desktop {
                    // All → CPU → Off → CPU + memory → All.
                    [-6, -1, 3, 4][tick % 4]
                } else {
                    previews[tick].1
                };
                for _ in 0..steps.unsigned_abs() {
                    let key = if steps > 0 {
                        agg_gui::Key::ArrowDown
                    } else {
                        agg_gui::Key::ArrowUp
                    };
                    app.on_key_down(key, Modifiers::default());
                }
                app.on_key_down(agg_gui::Key::Enter, Modifiers::default());
            }
            app.on_mouse_move(0., 0.);
        }
        if pages || nav_settings || nav {
            navigation::click(&mut app, &state, scene, tick)?;
        }
        if disk {
            use agg_gui::{widget::find_widget_screen_rect, Key, Modifiers, MouseButton};
            app.layout(Size::new(1100., 700.));
            app.paint(&mut GfxCtx::new(&mut fb));
            let r =
                find_widget_screen_rect(app.root(), "disk-view").ok_or("missing disk selector")?;
            let (x, y) = (r.x + r.width / 2., 700. - r.y - r.height / 2.);
            app.on_mouse_move(x, y);
            app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
            app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
            app.layout(Size::new(1100., 700.));
            app.on_key_down(
                if tick % 2 == 0 {
                    Key::ArrowDown
                } else {
                    Key::ArrowUp
                },
                Modifiers::default(),
            );
            app.on_key_down(Key::Enter, Modifiers::default());
        }
        for frame in 0..=last {
            navigation::reverse(&mut app, scene, tick, frame)?;
            let start = Instant::now();
            ui_thread::invoke_pending_actions();
            sample();
            app.layout(Size::new(1100., 700.));
            if transfer_tabs
                || memory_detail
                || scene == "drops"
                || matches!(
                    scene,
                    "correlate"
                        | "paging"
                        | "queue"
                        | "cores"
                        | "packets"
                        | "iops"
                        | "gpu"
                        | "gpu-memory"
                        | "npu"
                )
            {
                let r = agg_gui::widget::find_widget_screen_rect(
                    app.root(),
                    match scene {
                        "paging" => "compressor-plot",
                        "queue" => "demand-plot",
                        "cores" => "core-5-plot",
                        "pressure" => "pressure-plot",
                        "creation" => "creation-plot",
                        "reuse" => "reuse-plot",
                        "compressor" => "compressor-size-plot",
                        "backing" => "backing-plot",
                        "page-lists" => "page-lists-plot",
                        "cache" => "cache-plot",
                        "free-pages" => "free-pages-plot",
                        "composition" => "composition-plot",
                        "gpu" => "gpu-memory-plot",
                        "gpu-memory" => "gpu-shared-plot",
                        "npu" => "npu-power-plot",
                        "disk-events" => ["disk-errors-plot", "disk-retries-plot"][tick % 2],
                        "network-events" => [
                            "network-errors-plot",
                            "network-drops-plot",
                            "network-multicast-plot",
                            "network-packets-plot",
                        ][tick % 4],
                        "packet-size" if tick % 2 == 0 => "packet-size-plot",
                        "request-size" if tick % 2 == 0 => "disk-size-plot",
                        "packet-size" | "packets" | "drops" => "network-packets-plot",
                        "request-size" | "iops" => "disk-iops-plot",
                        _ => "flight-plot-0",
                    },
                )
                .ok_or("missing history plot")?;
                let t = (tick as f64 * 60. + frame as f64) * std::f64::consts::TAU / 120.;
                app.on_mouse_move(
                    r.x + r.width * (0.54 - 0.31 * t.cos()),
                    700. - r.y - r.height * 0.5,
                );
            }
            if scene == "cores" {
                app.layout(Size::new(1100., 700.));
            }
            if preview && frame >= 14 {
                let (control, _, expected) = previews[tick];
                let engine = matches!(
                    expected,
                    "Renderer" | "Tiler" | "Video decode" | "Video encode"
                );
                if engine || matches!(expected, "Super" | "CPU 0") {
                    let id = if engine {
                        "settings-gpu-engine"
                    } else {
                        "settings-cpu"
                    };
                    let reading = agg_gui::widget::find_widget_by_id(app.root(), id)
                        .and_then(|w| w.as_any()?.downcast_ref::<agg_gui::Label>())
                        .ok_or("missing preview reading")?;
                    if !reading.text_str().starts_with(expected) {
                        return Err(format!("expected preview {expected}").into());
                    }
                } else {
                    agg_gui::widget::find_widget_screen_rect(app.root(), expected)
                        .ok_or_else(|| format!("missing preview reading {expected}"))?;
                }
                // Stay on one plot for each sweep so the pointer never crosses a gutter.
                let plot = match control {
                    _ if expected == "settings-disk-read-size" => "settings-disk-read-size-plot",
                    _ if expected == "settings-packet-in-size" => "settings-packet-in-size-plot",
                    _ if engine => "settings-gpu-engine-plot",
                    "preview-network" => "settings-network-packets-plot",
                    "preview-disk" => "settings-byte-plot",
                    "preview-disk-metric" if expected == "settings-disk-read-latency" => {
                        "settings-disk-read-latency-plot"
                    }
                    "preview-disk-metric" => "settings-disk-response-plot",
                    _ => "settings-preview-graph",
                };
                let r = agg_gui::widget::find_widget_screen_rect(app.root(), plot)
                    .ok_or_else(|| format!("missing preview plot {plot}"))?;
                let t = (frame - 14) as f64 / (last - 14) as f64;
                let fraction = 0.22 + 0.54 * t * t * (3. - 2. * t);
                app.on_mouse_move(r.x + r.width * fraction, 700. - r.y - r.height * 0.5);
            }
            layout_time += start.elapsed();
            app.paint(&mut GfxCtx::new(&mut fb));
            times.push(start.elapsed().as_secs_f64() * 1000.);
            if let Some(writer) = animation
                .as_mut()
                .filter(|_| (loop_start..loop_start + loop_ticks).contains(&tick))
            {
                // End each movement with the same idle interval used by the virtual clock.
                writer.set_frame_delay(if frame == last { (60 - last) as u16 } else { 1 }, 60)?;
                frames.write(writer, 1100, fb.pixels_flipped())?;
            }
            if capture {
                std::fs::write(
                    format!("target/motion/{prefix}{tick}-{frame:02}.png"),
                    encode_png_rgba(&fb.pixels_flipped(), 1100, 700)?,
                )?;
            }
            let step = Duration::from_nanos(16_666_667);
            clock::advance(if frame == last {
                Duration::from_secs(1) - step * last
            } else {
                step
            });
        }
        if pages {
            navigation::report(state.page(), &times[times.len() - 60..]);
        }
    }
    if let Some(writer) = animation {
        writer.finish()?;
    }
    println!(
        "Mean sample and layout time {:.2} ms",
        layout_time.as_secs_f64() * 1000. / times.len() as f64
    );
    times.sort_by(f64::total_cmp);
    println!(
        "{} animated frames · mean {:.2} ms · p95 {:.2} ms",
        times.len(),
        times.iter().sum::<f64>() / times.len() as f64,
        times[times.len() * 95 / 100]
    );
    Ok(())
}
