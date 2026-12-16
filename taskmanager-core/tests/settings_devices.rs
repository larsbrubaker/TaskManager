//! Verify device-specific Settings previews and picker transitions.
mod common;
#[path = "settings/gpu.rs"]
mod gpu;
#[path = "settings/removal.rs"]
mod removal;
use agg_gui::{clock, ui_thread, Key, Modifiers, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{settings::Motion, AppState, Page};

#[test]
fn adapter_picker_survives_samples_and_fades_to_the_selected_history() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    let device = state.device();
    h.click("jump-graphs");
    settle(&mut h);
    h.click("preview-network");
    settle(&mut h);
    assert!(h.tooltip("settings-receive").unwrap().starts_with("Wi-Fi"));
    h.click("preview-device");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(h.tooltip("settings-receive").unwrap().starts_with("Wi-Fi"));
    settle(&mut h);
    assert_eq!(h.property("preview-device", "selected"), "1");
    let selected = h.tooltip("settings-receive").unwrap();
    assert!(!selected.starts_with("Wi-Fi"), "{selected}");
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    h.click("preview-disk");
    assert!(!h.visible("preview-device"));
    h.click("preview-network");
    assert_eq!(h.tooltip("settings-receive").unwrap(), selected);
    assert_eq!(state.device(), device);
}

#[test]
fn disk_picker_follows_identity_through_reorder_and_falls_back_on_removal() {
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let disk = |name: &str| DiskInfo {
        id: name.into(),
        name: name.into(),
        is_system: name == "System",
        ..Default::default()
    };
    let mut m = MachineInfo {
        disks: vec![disk("Media"), disk("Backup"), disk("System")],
        ..Default::default()
    };
    state.start_native(m.clone().into());
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.disks = m
        .disks
        .iter()
        .enumerate()
        .map(|(i, d)| DiskSample {
            id: d.id.clone(),
            read_bps: Reading::Value(1024. * (i + 1) as f64),
            ..Default::default()
        })
        .collect();
    state.ingest(s.into());
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-disk");
    assert!(h.tooltip("settings-read").unwrap().starts_with("System"));
    let first = h.label_text("settings-read");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(h.tooltip("settings-read").unwrap().starts_with("Media"));
    assert_ne!(first, h.label_text("settings-read"));
    m.disks.swap(0, 1);
    state.reload_machine();
    state.finish_machine_reload(Some(m.clone().into()));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "2");
    assert!(h.tooltip("settings-read").unwrap().starts_with("Media"));
    m.disks.remove(1);
    state.reload_machine();
    state.finish_machine_reload(Some(m.into()));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "0");
    assert_eq!(first, h.label_text("settings-read"));
}

#[test]
fn compact_preview_keeps_the_picker_and_neural_activity_in_view() {
    use taskmanager_core::language::Language;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    state.set_page(Page::Settings);
    state.edit_settings(|p| {
        p.language = Language::Spanish;
        p.motion = Motion::Off;
    });
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-network");
    assert_eq!(h.tooltip("preview-network").as_deref(), Some("Red"));
    if let Some(dir) = std::env::var_os("TM_INSPECT") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            std::path::Path::new(&dir).join("compact-picker.png"),
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    let menu = h.rect("preview-device");
    assert!(menu.width >= 160., "{menu:?}");
    assert!(menu.x + menu.width <= h.rect("preview-cpu").x);
    let end = h.rect("preview-thermals");
    assert!(end.x + end.width < h.size.width);
    let device = state.device();
    h.click("preview-npu");
    assert!(h.label_text("settings-npu").contains("Tiempo activo"));
    assert!(!h.visible("preview-device"));
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_eq!(h.property("preview-network", "label"), "Red");
    assert!(h.visible("settings-npu"));
    assert_eq!(state.device(), device);
}

#[test]
fn neural_picker_preserves_identity_and_distinguishes_missing_from_idle() {
    use taskmanager_core::{
        telemetry::{NpuInfo, NpuSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo {
        npus: ["Integrated", "Discrete"]
            .map(|name| NpuInfo {
                id: name.into(),
                name: name.into(),
                cores: Default::default(),
                blocks: Reading::Unavailable,
            })
            .into(),
        ..Default::default()
    };
    state.start_native(machine.clone().into());
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.npus = vec![NpuSample {
        id: "Discrete".into(),
        active_pct: Reading::Value(0.),
    }];
    state.ingest(s.into());
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-npu");
    assert!(h.label_text("settings-npu").ends_with("Unavailable"));
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(h.label_text("settings-npu").ends_with("0.0%"));
    machine.npus.reverse();
    state.reload_machine();
    state.finish_machine_reload(Some(machine.clone().into()));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "0");
    assert!(h.tooltip("settings-npu").unwrap().contains("Discrete"));
    machine.npus.clear();
    state.reload_machine();
    state.finish_machine_reload(Some(machine.into()));
    h.frame();
    assert!(!h.visible("preview-npu"));
    assert!(h.visible("settings-cpu"));
}

#[test]
fn turning_motion_off_mid_fade_settles_the_marker_with_the_graph() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(500));
    h.frame();
    h.click("preview-npu");
    clock::advance(Duration::from_millis(50));
    h.frame();
    assert!(h.visible("settings-cpu"));
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    assert!(h.visible("settings-npu"));
    let center = |id| {
        let rect = h.rect(id);
        rect.x + rect.width / 2.
    };
    assert!((center("preview-marker") - center("preview-npu")).abs() < 1.);
}

#[test]
fn energy_and_thermal_previews_keep_their_own_sensor_and_units() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    let device = state.device();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(400));
        h.frame();
    };
    let next = |h: &mut Harness| {
        h.click("preview-device");
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
    };
    h.click("jump-graphs");
    settle(&mut h);
    h.click("preview-energy");
    settle(&mut h);
    assert!(h.label_text("settings-watts").ends_with(" W"));
    next(&mut h);
    settle(&mut h);
    assert!(h.tooltip("settings-watts").unwrap().contains("CPU"));
    h.click("preview-thermals");
    clock::advance(Duration::from_millis(80));
    h.frame();
    assert!(h.visible("settings-watts"));
    assert!(!h.visible("settings-hotspot"));
    settle(&mut h);
    assert!(h.label_text("settings-hotspot").ends_with("°C"));
    next(&mut h);
    settle(&mut h);
    assert!(h.label_text("settings-fan").ends_with(" RPM"));
    next(&mut h);
    settle(&mut h);
    assert!(h.label_text("settings-sensor").ends_with("°C"));
    state.edit_settings(|s| {
        s.temperature = taskmanager_core::format::TemperatureUnit::Fahrenheit;
        s.motion = Motion::Off;
    });
    h.frame();
    assert!(h.label_text("settings-sensor").ends_with("°F"));
    h.click("preview-energy");
    assert_eq!(h.property("preview-device", "selected"), "1");
    assert!(h.tooltip("settings-watts").unwrap().contains("CPU"));
    h.click("preview-thermals");
    assert_eq!(h.property("preview-device", "selected"), "2");
    assert!(h.label_text("settings-sensor").ends_with("°F"));
    assert_eq!(state.device(), device);
}

#[test]
fn single_sensor_is_named_and_missing_power_is_never_inferred() {
    use taskmanager_core::{
        telemetry::{PowerSource, SensorInfo, SensorKind, SensorSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut m = MachineInfo::default();
    m.sensors.push(SensorInfo {
        id: "fan".into(),
        name: "Chassis fan".into(),
        kind: SensorKind::Fan,
    });
    state.start_native(m.clone().into());
    state.set_page(Page::Settings);
    state.edit_settings(|s| s.motion = Motion::Off);
    let sample = |generation, watts, rpm| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.source = Reading::Value(PowerSource::Ac);
        s.power.system_w = watts;
        s.sensors.push(SensorSample {
            id: "fan".into(),
            kind: SensorKind::Fan,
            value: rpm,
        });
        state.ingest(s.into());
    };
    sample(1, Reading::Unavailable, Reading::Value(0.));
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(840., 640.);
    h.frame();
    h.click("jump-graphs");
    assert!(!h.visible("preview-energy"));
    h.click("preview-thermals");
    assert_eq!(h.label_text("preview-source"), "Chassis fan");
    assert_eq!(h.label_text("settings-fan"), "Fan speed  0 RPM");
    sample(2, Reading::Value(5.25), Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("settings-fan"), "Fan speed  Unavailable");
    h.click("preview-energy");
    assert_eq!(h.label_text("settings-watts"), "Power draw  5.25 W");
    sample(3, Reading::Unavailable, Reading::Value(400.));
    h.frame();
    assert_eq!(h.label_text("settings-watts"), "Power draw  Unavailable");
    h.click("preview-thermals");
    m.sensors.clear();
    state.reload_machine();
    state.finish_machine_reload(Some(m.into()));
    h.frame();
    assert!(!h.visible("preview-thermals"));
    assert!(h.visible("settings-cpu"));
}

#[test]
fn compressed_history_and_live_readings_fit_every_compact_preview() {
    use taskmanager_core::{
        language::Language,
        settings::{DisplayFont, Spacing},
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Settings);
    state.edit_settings(|p| {
        p.language = Language::Spanish;
        p.motion = Motion::Off;
        p.compress = true;
        p.spacing = Spacing::Px16;
        p.display_font = DisplayFont::CascadiaCode;
    });
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    for resource in [
        "cpu",
        "memory",
        "compressor",
        "backing",
        "page-lists",
        "cache",
        "free-pages",
        "composition",
        "swap",
        "compressor-activity",
        "page-io",
        "fault",
        "reuse",
        "creation",
        "gpu",
        "renderer",
        "tiler",
        "decode",
        "encode",
        "npu",
        "network",
        "disk",
        "energy",
        "thermals",
    ] {
        if matches!(
            resource,
            "renderer"
                | "tiler"
                | "decode"
                | "encode"
                | "compressor"
                | "backing"
                | "page-lists"
                | "cache"
                | "free-pages"
                | "composition"
                | "swap"
                | "compressor-activity"
                | "page-io"
                | "fault"
                | "reuse"
                | "creation"
        ) {
            h.click("preview-device");
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
            h.app.on_key_down(Key::Enter, Modifiers::default());
            h.frame();
            if matches!(resource, "renderer" | "tiler" | "decode" | "encode") {
                let reading =
                    agg_gui::widget::find_widget_by_id(h.app.root(), "settings-gpu-engine")
                        .unwrap()
                        .as_any()
                        .unwrap()
                        .downcast_ref::<agg_gui::Label>()
                        .unwrap();
                assert_eq!(reading.shown_text(), reading.text_str(), "{resource}");
                assert!(reading.text_str().ends_with('%'));
            } else if resource == "compressor" {
                assert!(h.visible("settings-compressed"));
            } else if resource == "composition" {
                for (key, prefix) in [
                    ("app", "Memoria de apps"),
                    ("wired", "Fija"),
                    ("compressed", "Comprimida"),
                ] {
                    let id = format!("settings-composition-{key}");
                    assert!(h.label_text(&id).starts_with(prefix));
                    assert_eq!(h.property(&id, "ellipsis_active"), "false", "{key}");
                }
            } else if resource == "free-pages" {
                assert!(h.label_text("settings-free").starts_with("Libre  "));
                assert!(h
                    .label_text("settings-speculative")
                    .starts_with("Especulativa  "));
            } else if resource == "cache" {
                assert!(h.label_text("settings-cached").starts_with("En caché  "));
                assert!(h.label_text("settings-purgeable").starts_with("Purgable  "));
            } else if resource == "page-lists" {
                assert!(h.label_text("settings-active").starts_with("Activa  "));
                assert!(h.label_text("settings-inactive").starts_with("Inactiva  "));
            } else if resource == "backing" {
                assert!(h.label_text("settings-anonymous").starts_with("Anónimas  "));
                assert!(h
                    .label_text("settings-file-backed")
                    .starts_with("De archivos  "));
            } else {
                let key = resource.trim_end_matches("-activity");
                assert!(h.visible(&format!("settings-{key}-plot")), "{resource}");
                assert!(h.visible("settings-page-units"));
            }
        } else {
            h.click(&format!("preview-{resource}"));
        }
        if let Some(dir) = std::env::var_os("TM_INSPECT") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&dir).join(format!("compact-{resource}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        let graph = h.rect("settings-preview-graph");
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), "settings-preview-range")
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str(), "{resource}");
        assert!(graph.height >= 72., "{resource} {graph:?}");
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        h.frame();
        assert_eq!(h.rect("settings-preview-graph"), graph);
    }
}

#[test]
fn memory_picker_fades_to_compressor_only_with_measured_sizes() {
    use taskmanager_core::{language::Language, Reading::Value, Snapshot};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(Page::Settings);
    let sample = |generation, original| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.used = Value(4 << 30);
        s.memory.total = Value(8 << 30);
        s.memory.compressed = Value(1 << 30);
        s.memory.compressor_original = original;
        state.ingest(s.into());
    };
    sample(1, None);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    h.click("jump-graphs");
    settle(&mut h);
    h.click("preview-memory");
    settle(&mut h);
    assert!(!h.visible("preview-device"));
    sample(2, Some(Value(3 << 30)));
    h.frame();
    assert!(h.visible("preview-device"));
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(h.visible("settings-memory"));
    settle(&mut h);
    assert_eq!(h.label_text("settings-original"), "Original size  3.0 GB");
    assert_eq!(h.label_text("settings-compressed"), "Compressed  1.0 GB");
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.language = Language::Spanish;
        p.compress = true;
    });
    h.size = Size::new(820., 700.);
    h.frame();
    h.click("preview-cpu");
    h.click("preview-memory");
    assert_eq!(h.label_text("settings-original"), "Tamaño original  3.0 GB");
    assert_eq!(h.property("preview-device", "selected"), "1");
    let range = h.rect("settings-preview-range");
    let graph = h.rect("settings-preview-graph");
    assert!(range.y + range.height <= graph.y);
    sample(3, None);
    h.frame();
    assert_eq!(
        h.label_text("settings-original"),
        "Tamaño original  No disponible"
    );
    sample(4, Some(Value(0)));
    h.frame();
    assert_eq!(h.label_text("settings-original"), "Tamaño original  0 B");
    state.start_native(Default::default());
    sample(1, None);
    h.frame();
    assert!(!h.visible("preview-device"));
    assert!(h.visible("settings-memory"));
}

#[test]
fn commit_preview_follows_the_selected_series_when_zswap_appears() {
    use taskmanager_core::{language::Language, Reading::Value, Snapshot};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(Page::Settings);
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.language = Language::Spanish;
        p.compress = true;
    });
    let sample = |generation, compressor| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.memory.used = Value(4 << 30);
        s.memory.total = Value(8 << 30);
        s.memory.committed = Value((generation + 5) << 30);
        s.memory.commit_limit = Some(Value(5 << 30));
        if compressor {
            s.memory.compressed = Value(1 << 30);
            s.memory.compressor_original = Some(Value(2 << 30));
        }
        state.ingest(s.into());
    };
    sample(1, false);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 640.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-memory");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-committed"), "Confirmada  6.0 GB");
    assert_eq!(h.property("preview-device", "selected"), "1");
    for generation in 2..=60 {
        clock::advance(Duration::from_secs(1));
        sample(generation, true);
    }
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "2");
    assert_eq!(h.label_text("settings-committed"), "Confirmada  65.0 GB");
    assert_eq!(
        h.label_text("settings-commit-limit"),
        "Límite de compromiso  5.0 GB"
    );
    assert!(!h.visible("settings-compressed"));
    if let Some(path) = std::env::var_os("TM_COMMIT_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 640);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 640).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn neural_picker_skips_inventory_until_samples_arrive() {
    use taskmanager_core::{
        telemetry::{NpuInfo, NpuSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            npus: ["Integrated", "Discrete"]
                .map(|name| NpuInfo {
                    id: name.into(),
                    name: name.into(),
                    cores: Reading::Value(16),
                    blocks: Reading::Unsupported,
                })
                .into(),
            ..Default::default()
        }
        .into(),
    );
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let sample = |generation, ids: &[&str]| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.npus = ids
            .iter()
            .map(|id| NpuSample {
                id: id.to_string(),
                active_pct: Reading::Value(25.),
            })
            .collect();
        state.ingest(s.into());
    };
    sample(1, &["Discrete"]);
    let mut h = Harness::with_state(state.clone());
    h.click("jump-graphs");
    h.click("preview-npu");
    assert!(h.label_text("settings-npu").ends_with("25.0%"));
    assert!(!h.visible("preview-device"));
    sample(2, &["Integrated", "Discrete"]);
    h.frame();
    assert!(h.visible("preview-device"));
    assert!(h.tooltip("settings-npu").unwrap().contains("Discrete"));
}

#[test]
fn preview_strip_preserves_focus_targets_and_an_open_picker_across_rate_changes() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Fps60);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(500));
    h.frame();
    h.mark("preview-network");
    h.click_before_frame("preview-network");
    clock::advance(Duration::from_millis(60));
    h.frame();
    let marker = h.rect("preview-marker");
    assert!(marker.x > h.rect("preview-cpu").x + 5. && marker.x < h.rect("preview-network").x);
    assert!(h.is_marked("preview-network"));
    h.click("preview-cpu");
    assert_eq!(marker, h.rect("preview-marker"));
    h.click("preview-network");
    h.click("preview-device");
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    assert!(h.is_marked("preview-network"));
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "1");
    assert!((h.rect("preview-marker").x - h.rect("preview-network").x - 5.).abs() < 0.01);
    for (width, key, expected) in [(800., Key::ArrowUp, "0"), (1100., Key::ArrowDown, "1")] {
        h.click("preview-device");
        h.app.on_key_down(key, Modifiers::default());
        h.size.width = width;
        h.frame();
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
        assert_eq!(h.property("preview-device", "selected"), expected);
        assert!((h.rect("preview-marker").x - h.rect("preview-network").x - 5.).abs() < 0.01);
    }
}

#[test]
fn preview_strip_leaves_room_for_the_device_name_at_intermediate_widths() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-network");
    use taskmanager_core::language::Language;
    for lang in [Language::English, Language::Spanish] {
        h.state.edit_settings(|p| p.language = lang);
        for w in [1100., 980., 940., 920., 900., 800.] {
            h.size.width = w;
            h.frame();
            assert_eq!(
                h.property("interval-hint", "ellipsis_active"),
                "false",
                "{lang:?} {w}"
            );
            let device = h.rect("preview-device");
            assert!(device.width >= 160., "{lang:?} {w} {device:?}");
            assert!(device.x + device.width <= h.rect("preview-cpu").x);
            if let Some(dir) = std::env::var_os("TM_INSPECT") {
                let mut fb = agg_gui::Framebuffer::new(w as u32, 700);
                h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("strip-{lang:?}-{w}.png")),
                    agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), w as u32, 700)
                        .unwrap(),
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn preview_strip_retains_full_size_targets_at_the_web_demo_width() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1242., 791.);
    h.frame();
    h.click("jump-graphs");
    for width in [1242., 940., 1242.] {
        h.size.width = width;
        h.frame();
        if width == 1242. {
            for (name, x) in [
                ("gpu", 738.),
                ("npu", 787.),
                ("memory", 844.),
                ("disk", 903.),
                ("network", 967.),
                ("energy", 1021.),
                ("thermals", 1083.),
            ] {
                let r = h.rect(&format!("preview-{name}"));
                assert!(
                    r.width >= 48. && (x - r.x - r.width / 2.).abs() < 10.,
                    "{name}: {r:?}"
                );
            }
        }
    }
}
