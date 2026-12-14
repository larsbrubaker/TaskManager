//! Verify GPU allocations and engine selection in the live Settings preview.
use super::*;

#[test]
fn gpu_preview_tracks_adapter_identity_and_current_memory_accounting() {
    use taskmanager_core::{
        telemetry::{GpuInfo, GpuSample},
        MachineInfo,
        Reading::Value,
        Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo {
        gpus: ["Integrated", "Discrete"]
            .map(|name| GpuInfo {
                id: name.into(),
                name: name.into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    state.start_native(machine.clone().into());
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.gpus = vec![
        GpuSample {
            id: "Integrated".into(),
            util_pct: Value(15.),
            memory_used: Value(1 << 30),
            ..Default::default()
        },
        GpuSample {
            id: "Discrete".into(),
            util_pct: Value(65.),
            memory_used: Value(2 << 30),
            shared_used: Some(Value(0)),
            shared_limit: Some(16 << 30),
            memory_total: Value(8 << 30),
            ..Default::default()
        },
    ];
    state.ingest(sample.into());
    let device = state.device();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-gpu");
    assert!(h.label_text("settings-gpu").contains("15.0%"));
    assert!(h.label_text("settings-gpu-memory").contains("1.0 GB"));
    assert!(!h.visible("settings-gpu-shared"));
    // The initially displayed device is a selection too.
    machine.gpus.reverse();
    state.reload_machine();
    state.finish_machine_reload(Some(machine.clone().into()));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "1");
    assert!(h.label_text("settings-gpu").contains("15.0%"));
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowUp, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(h.label_text("settings-gpu").contains("65.0%"));
    assert!(h
        .label_text("settings-gpu-dedicated")
        .contains("2.0 GB / 8.0 GB"));
    assert!(h
        .label_text("settings-gpu-shared")
        .contains("0 B / 16.0 GB"));
    assert!(!h.visible("settings-gpu-memory"));
    for width in [1100, 800] {
        h.size = Size::new(f64::from(width), 700.);
        h.frame();
        let last = h.rect("settings-gpu-shared");
        assert!(last.x + last.width <= h.size.width);
        assert!(h
            .tooltip("settings-gpu-shared")
            .unwrap()
            .contains("16.0 GB"));
        if let Some(dir) = std::env::var_os("TASKMANAGER_GPU_SETTINGS_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(width, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&dir).join(format!("split-{width}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), width, 700).unwrap(),
            )
            .unwrap();
        }
    }
    machine.gpus.reverse();
    state.reload_machine();
    state.finish_machine_reload(Some(machine.clone().into()));
    h.frame();
    assert_eq!(h.property("preview-device", "selected"), "1");
    assert!(h.tooltip("settings-gpu").unwrap().contains("Discrete"));
    machine.gpus.clear();
    state.reload_machine();
    state.finish_machine_reload(Some(machine.into()));
    h.frame();
    assert!(!h.visible("preview-gpu"));
    assert!(h.visible("settings-cpu"));
    assert_eq!(state.device(), device);
}

#[test]
fn gpu_engine_preview_follows_its_adapter_through_gaps_and_reordering() {
    use taskmanager_core::{
        telemetry::{EngineClass, GpuEngines, GpuInfo, GpuSample},
        MachineInfo,
        Reading::Value,
        Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo {
        gpus: ["first", "second"]
            .map(|id| GpuInfo {
                id: id.into(),
                name: "Twin".into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    state.start_native(machine.clone().into());
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let push = |generation, measured| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.gpus = vec![
            GpuSample {
                id: "first".into(),
                util_pct: Value(14.),
                ..Default::default()
            },
            GpuSample {
                id: "second".into(),
                util_pct: Value(27.),
                memory_used: Value(1024),
                engines: Some(GpuEngines {
                    renderer_pct: Value(0.),
                    ..Default::default()
                }),
                queues: if measured {
                    [(EngineClass::Decode, 63.)].into()
                } else {
                    Default::default()
                },
                ..Default::default()
            },
        ];
        state.ingest(s.into());
    };
    push(1, false);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-gpu");
    let next = |h: &mut Harness, count| {
        h.click("preview-device");
        for _ in 0..count {
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        }
        h.app.on_key_down(Key::Enter, Modifiers::default());
        h.frame();
    };
    next(&mut h, 2);
    assert!(h
        .label_text("settings-gpu-engine")
        .contains("Renderer  0.0%"));
    assert!(h.label_text("settings-gpu").contains("27.0%"));
    assert!(!h.visible("settings-gpu-memory"));
    push(2, true);
    h.frame();
    next(&mut h, 1);
    assert!(h
        .label_text("settings-gpu-engine")
        .contains("Video decode  63.0%"));
    assert_eq!(
        h.rect("settings-preview-graph").height,
        h.rect("settings-gpu-engine-plot").height
    );
    machine.gpus.reverse();
    state.reload_machine();
    state.finish_machine_reload(Some(machine.clone().into()));
    push(3, false);
    h.frame();
    assert!(h.label_text("settings-gpu-engine").contains("Unavailable"));
    assert!(h.label_text("settings-gpu").contains("27.0%"));
    push(4, true);
    h.frame();
    assert!(h.label_text("settings-gpu-engine").contains("63.0%"));
    // A recording without this engine should retain the adapter overview.
    machine.gpus.reverse();
    state.start_native(machine.into());
    push(5, false);
    h.frame();
    assert!(!h.visible("settings-gpu-engine"));
    assert!(h.label_text("settings-gpu").contains("27.0%"));
    assert_eq!(h.property("preview-device", "selected"), "1");
}
