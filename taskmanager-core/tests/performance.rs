//! Click through the actual dashboard into Performance, including a live refresh
//! during the core grid view and non-default devices at minimum window size.
mod common;
#[path = "performance/controls.rs"]
mod controls;
#[path = "performance/gpu_memory.rs"]
mod gpu_memory;
#[path = "performance/memory.rs"]
mod memory;
#[path = "performance/numa.rs"]
mod numa;
#[path = "performance/responsive.rs"]
mod responsive;
#[path = "performance/storage.rs"]
mod storage;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{AppState, Page, SeriesId};

#[test]
fn performance_drilldown_and_cpu_mode_survive_live_ticks() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("summary-memory-card");
    assert_eq!(state.page(), Page::Performance);
    assert_eq!(h.label_text("performance-title"), "Memory");
    h.click("device-cpu");
    assert_eq!(h.label_text("performance-title"), "CPU");
    assert_eq!(h.label_text("stat-Sockets"), "1");
    assert_eq!(h.label_text("stat-L1 cache"), "2.4 MB");
    assert_eq!(h.label_text("stat-L2 cache"), "22.0 MB");
    assert_eq!(
        h.tooltip("stat-L1 cache").as_deref(),
        Some("Super  4 × 320.0 KB · Efficiency  6 × 192.0 KB")
    );
    assert_eq!(
        h.tooltip("stat-L2 cache").as_deref(),
        Some("Super  1 × 16.0 MB · Efficiency  1 × 6.0 MB")
    );
    assert_eq!(h.label_text("stat-Virtualization"), "Supported");
    assert_eq!(
        h.tooltip("stat-Virtualization").as_deref(),
        Some("Apple Hypervisor supported")
    );
    assert!(!h.visible("stat-Governor"));
    assert!(h.visible("core-9"));
    h.click("cpu-overall");
    h.click("cpu-mode");
    assert!(h.visible("core-9"));
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    assert!(h.label_text("core-9").ends_with('%'));
    state.edit_settings(|prefs| prefs.smooth = false);
    h.frame();
    assert!(h.visible("core-9"));
    h.click("cpu-mode");
    assert!(!h.visible("core-0"));
    for (card, title) in [
        ("cpu-meter", "CPU"),
        ("temperature-meter", "CPU"),
        ("power-meter", "Energy"),
        ("gpu-meter", "GPU 0"),
        ("disk", "Macintosh HD"),
        ("network", "Wi-Fi"),
        ("npu", "NPU 0"),
        ("pressure", "Memory"),
    ] {
        state.set_page(Page::Summary);
        h.frame();
        h.click(&format!("summary-{card}"));
        assert_eq!(h.label_text("performance-title"), title);
    }
    assert_eq!(state.device(), SeriesId::MemoryUsed);
}

#[test]
fn static_inventory_keeps_its_category_and_processor_shows_live_cores() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::SystemInfo);
    let mut h = Harness::with_state(state.clone());
    assert_eq!(h.label_text("fact-0"), "demo-macbook");
    let button = h.rect("category-0");
    let title = h.rect("category-label-0");
    assert!(
        button.height >= 40.
            && title.height >= 14.
            && (button.y + button.height / 2. - title.y - title.height / 2.).abs() < 1.,
        "{button:?} {title:?}"
    );
    h.click("category-1");
    assert_eq!(h.label_text("category-title"), "Processor");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    assert_eq!(h.label_text("fact-0"), "Apple M5");
    state.set_page(Page::Processor);
    h.frame();
    assert_eq!(h.label_text("chip-name"), "Apple M5");
    assert!(h.label_text("core-9").ends_with('%'));
    state.edit_settings(|prefs| prefs.smooth = false);
    h.frame();
    assert!(h.visible("core-9"));
    state.set_page(Page::Users);
    h.frame();
    assert!(h.label_text("process-count").ends_with("groups"));
}

#[test]
fn all_core_percentages_fit_at_minimum_size() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    state.set_page(Page::Processor);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    for i in 0..10 {
        let id = format!("core-{i}");
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), &id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str());
    }
}

#[test]
fn gpu_drilldown_and_replay_preserve_engine_gaps() {
    use std::sync::Arc;
    use taskmanager_core::{
        telemetry::{GpuEngines, GpuInfo, GpuSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let gpu = GpuInfo {
        id: "accelerator".into(),
        name: "Test adapter".into(),
        cores: Reading::Value(8),
    };
    state.start_native(Arc::new(MachineInfo {
        gpus: vec![gpu.clone()],
        ..Default::default()
    }));
    let sample = |generation, engines| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.gpus.push(GpuSample {
            id: gpu.id.clone(),
            util_pct: Reading::Value(45.),
            engines,
            ..Default::default()
        });
        state.ingest(Arc::new(s));
    };
    let engines = GpuEngines {
        renderer_pct: Reading::Value(0.),
        tiler_pct: Reading::Value(17.),
    };
    sample(1, Some(engines.clone()));
    let mut h = Harness::with_state(state.clone());
    h.click("summary-gpu-meter");
    assert_eq!(state.device(), SeriesId::GpuUtil(gpu.id.clone()));
    assert_eq!(h.label_text("gpu-renderer"), "0.0%");
    assert_eq!(h.label_text("gpu-tiler"), "17.0%");
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    sample(2, None);
    h.frame();
    assert_eq!(h.label_text("gpu-tiler"), "Unavailable");
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("gpu-tiler"), "17.0%");
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("gpu-renderer"), "Unavailable");
}

#[test]
fn engine_categories_keep_their_own_history_across_gaps_and_replay() {
    use std::sync::Arc;
    use taskmanager_core::{
        telemetry::{EngineClass::*, GpuInfo, GpuSample},
        MachineInfo, Reading, Snapshot, ThemeChoice,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let id = "test-card";
    state.start_native(Arc::new(MachineInfo {
        gpus: vec![GpuInfo {
            id: id.into(),
            name: "Simulated graphics adapter".into(),
            cores: Reading::Unsupported,
        }],
        ..Default::default()
    }));
    state.set_theme(ThemeChoice::Dark);
    state.show_performance(SeriesId::GpuUtil(id.into()));
    let ingest = |generation: u64, missing: bool| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        let t = generation as f32;
        let mut queues = std::collections::BTreeMap::from([
            (Graphics, 44. + 16. * (t / 4.).sin() + 5. * t.cos()),
            (Compute, 19. + 14. * (t / 3.).cos()),
            (
                Copy,
                if generation.is_multiple_of(5) {
                    0.
                } else {
                    9. + 7. * t.sin()
                },
            ),
            (Decode, 33. + 10. * (t / 5.).cos()),
        ]);
        if missing {
            queues.remove(&Compute);
        }
        s.gpus.push(GpuSample {
            id: id.into(),
            util_pct: queues.values().copied().reduce(f32::max).into(),
            queues,
            memory_used: Reading::Value(3 << 30),
            memory_total: Reading::Value(8 << 30),
            shared_used: Some(Reading::Value(352 << 20)),
            shared_limit: Some(16 << 30),
            ..Default::default()
        });
        state.ingest(Arc::new(s));
    };
    for i in 1..=60 {
        ingest(i, false);
    }
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.label_text("gpu-Copy"), "0.0%");
    assert_eq!(h.label_text("stat-Shared memory"), "352.0 MB / 16.0 GB");
    assert_eq!(h.label_text("stat-Dedicated"), "3.0 GB / 8.0 GB");
    assert_eq!(h.label_text("gpu-dedicated-percent"), "37.5%");
    assert_eq!(h.label_text("gpu-shared-percent"), "2.1%");
    let before = h.label_text("gpu-Compute");
    assert!(h.rect("gpu-Decode").y > 0.);
    if let Some(path) = std::env::var_os("TASKMANAGER_QUEUE_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            &path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
        state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
        h.frame();
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            std::path::Path::new(&path).with_extension("es.png"),
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
        state.edit_settings(|s| s.language = taskmanager_core::language::Language::English);
        h.frame();
    }
    h.click("status-record");
    ingest(61, true);
    h.frame();
    assert_eq!(h.label_text("gpu-Compute"), "Unavailable");
    state.set_page(Page::Processor);
    h.frame();
    assert_eq!(h.label_text("processor-0-gpu-Compute"), "Unavailable");
    assert!(h.label_text("processor-0-gpu-Decode").ends_with('%'));
    h.click("processor-gpu-0");
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("gpu-Compute"), before);
    assert_eq!(h.label_text("stat-Shared memory"), "352.0 MB / 16.0 GB");
    clock::advance(Duration::from_secs(2));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("gpu-Compute"), "Unavailable");
}

#[test]
fn class_charts_use_complete_samples_and_keep_the_selected_mode() {
    use std::sync::Arc;
    use taskmanager_core::{
        telemetry::{CoreClass, CoreSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut m = MachineInfo::default();
    m.cpu.logical_cores = 3;
    m.cpu.core_classes = vec![
        CoreClass {
            name: "Performance".into(),
            logical_indices: vec![0, 2],
        },
        CoreClass {
            name: "Efficiency".into(),
            logical_indices: vec![1],
        },
    ];
    state.start_native(Arc::new(m));
    let sample = |generation, last| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.cpu.per_cpu = [Reading::Value(20.), Reading::Value(0.), last]
            .map(|util_pct| CoreSample {
                util_pct,
                ..Default::default()
            })
            .to_vec();
        state.ingest(Arc::new(s));
    };
    sample(1, Reading::Value(60.));
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    assert!(!h.visible("cpu-numa"));
    h.click("cpu-classes");
    assert_eq!(h.label_text("class-rate-0"), "40.0%");
    assert_eq!(h.label_text("class-rate-1"), "0.0%");
    assert!(h.rect("class-rate-0").x < h.rect("class-rate-1").x);
    clock::advance(Duration::from_secs(1));
    sample(2, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("class-rate-0"), "Unavailable");
    state.edit_settings(|s| s.compress = true);
    h.click("device-memory");
    h.click("device-cpu");
    assert_eq!(h.label_text("class-rate-1"), "0.0%");
    h.click("cpu-mode");
    assert!(h.visible("core-2"));
    h.click("cpu-overall");
    assert!(!h.visible("core-2"));
    assert!(!h.visible("class-rate-0"));
}

#[test]
fn performance_storage_and_network_open_the_corresponding_pages() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("summary-disk");
    assert!(h.label_text("disk-activity").ends_with('%'));
    assert!(h.label_text("disk-response").ends_with(" ms"));
    assert!(h.rect("disk-response").x > h.rect("disk-activity").x);
    assert_eq!(h.label_text("transfer-window"), "60 samples");
    assert!(!h.visible("storage-details"));
    assert_eq!(state.page(), Page::Performance);
    state.show_summary();
    h.frame();
    h.click("summary-network");
    assert_eq!(h.label_text("transfer-window"), "60 samples");
    assert_eq!(h.label_text("stat-Receive"), "Receive");
    assert_eq!(h.label_text("stat-Send"), "Send");
    h.click("connection-details");
    assert_eq!(state.page(), Page::Connections);
}

#[test]
fn selection_follows_the_device_and_reverses_from_its_current_position() {
    use taskmanager_core::settings::Motion;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let center = |id: &str, h: &Harness| {
        let r = h.rect(id);
        r.y + r.height / 2.
    };
    let top = center("device-cpu", &h);
    let memory = center("device-memory", &h);
    assert_eq!(center("device-marker", &h), memory);
    h.click("device-cpu");
    clock::advance(Duration::from_millis(60));
    h.frame();
    let halfway = center("device-marker", &h);
    assert!(memory < halfway && halfway < top);
    h.click("device-memory");
    assert_eq!(center("device-marker", &h), halfway);
    state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert_eq!(center("device-marker", &h), memory);
}

#[test]
fn opening_a_sensor_reveals_the_selected_device() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    let (id, key) = taskmanager_core::ui::pages::performance::device_choices(&state)
        .into_iter()
        .rev()
        .find(|(id, _)| matches!(id, SeriesId::Sensor(_)))
        .unwrap();
    state.show_performance(id);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let row = h.rect(&format!("device-{key}"));
    assert!(row.y >= 36. && row.y + row.height <= 646., "{row:?}");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    assert_eq!(row, h.rect(&format!("device-{key}")));
}

#[test]
fn processor_compares_core_classes_and_opens_the_matching_engines() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    state.set_page(Page::Processor);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    clock::advance(Duration::from_millis(400));
    h.frame();
    for (index, class) in ["Super", "Efficiency"].iter().enumerate() {
        let data = state.telemetry().unwrap();
        let sample = data
            .latest()
            .unwrap()
            .sensor(&format!("cpu/residency/{class}"))
            .unwrap();
        let shown = h.label_text(&format!("cluster-active-{index}"));
        assert_eq!(
            shown,
            taskmanager_core::format::format_percent((*sample.value.value().unwrap()).into())
        );
        assert_ne!(shown, h.label_text(&format!("processor-{index}")));
        assert!(h.rect(&format!("cluster-meter-{index}")).width > 100.);
    }
    assert!(h.rect("core-0").x < h.rect("core-4").x);
    assert!((h.rect("core-0").y - h.rect("core-4").y).abs() < 1.);
    assert!(h.rect("processor-0-gpu-tiler").y > 100.);
    assert!(h.label_text("processor-0-gpu-Decode").ends_with('%'));
    assert!(h.label_text("processor-0-gpu-Encode").ends_with('%'));
    let tiler = h.label_text("processor-0-gpu-tiler");
    assert!(tiler.ends_with('%'));
    h.click("processor-gpu-0");
    assert_eq!(state.device(), SeriesId::GpuUtil("gpu0".into()));
    assert_eq!(h.label_text("gpu-tiler"), tiler);
    state.set_page(Page::Processor);
    state.edit_settings(|prefs| {
        prefs.colored = false;
        prefs.language = taskmanager_core::language::Language::Spanish;
    });
    h.frame();
    assert_eq!(h.label_text("cluster-label-1"), "Clúster activo");
    assert!(h.label_text("processor-1-name").contains("Eficiencia"));
    h.click("processor-class-1");
    assert_eq!(state.device(), SeriesId::CpuTotal);
    assert!(h.visible("class-rate-1"));
}

#[test]
fn response_time_chart_survives_idle_periods_and_replay_without_inventing_activity() {
    use std::sync::Arc;
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo {
        disks: vec![DiskInfo {
            id: "disk0".into(),
            name: "Drive".into(),
            is_system: true,
            ..Default::default()
        }],
        ..Default::default()
    }));
    state.show_performance(SeriesId::DiskRead("disk0".into()));
    let sample = |generation, ms| {
        clock::advance(Duration::from_secs(1));
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        snapshot.disks.push(DiskSample {
            id: "disk0".into(),
            response_ms: ms,
            in_flight: (generation == 1).then_some(7),
            active_pct: Reading::Unsupported,
            ..Default::default()
        });
        state.ingest(Arc::new(snapshot));
    };
    sample(1, Reading::Value(0.125));
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_eq!(h.label_text("disk-response"), "0.12 ms");
    assert_eq!(h.label_text("disk-in-flight"), "7");
    assert!(!h.visible("disk-activity"));
    h.click("status-record");
    sample(2, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("disk-response"), "Unavailable");
    assert_eq!(h.label_text("disk-in-flight"), "Unavailable");
    assert_eq!(
        state
            .telemetry()
            .unwrap()
            .history()
            .get(&SeriesId::DiskResponse("disk0".into()))
            .unwrap()
            .latest(),
        Some(Reading::Unavailable)
    );
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("disk-response"), "0.12 ms");
    assert_eq!(h.label_text("disk-in-flight"), "7");
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("disk-response"), "Unavailable");
    assert_eq!(h.label_text("disk-in-flight"), "Unavailable");
}

#[test]
fn physical_disk_meter_animates_activity_independently_of_transfer_scale() {
    use agg_gui::{widget::find_widget_by_id_mut, Framebuffer, GfxCtx};
    use std::sync::Arc;
    use taskmanager_core::{
        platform::parse::physical_disk::Counters, settings::Motion, telemetry::DiskInfo,
        MachineInfo, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let id = "PhysicalDrive0";
    state.start_native(Arc::new(MachineInfo {
        disks: vec![DiskInfo {
            id: id.into(),
            name: "Disk 0 C:".into(),
            is_system: true,
            ..Default::default()
        }],
        ..Default::default()
    }));
    state.show_performance(SeriesId::DiskRead(id.into()));
    let send = |generation, idle, bytes| {
        let mut data = Counters::default();
        for (map, v) in data
            .rates
            .iter_mut()
            .zip([bytes, 512., 1., 2., idle, 0.0025])
        {
            map.insert("0 C:".into(), v);
        }
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(data.sample(id.into(), "0 C:"));
        state.ingest(Arc::new(s));
    };
    let paint = |h: &mut Harness| {
        h.frame();
        let meter = find_widget_by_id_mut(h.app.root_mut(), "performance-meter").unwrap();
        let mut fb = Framebuffer::new(900, 32);
        meter.paint(&mut GfxCtx::new(&mut fb));
        fb.pixels_flipped()
    };
    send(1, 90., 1024.);
    let mut h = Harness::with_state(state.clone());
    let before = paint(&mut h);
    clock::advance(Duration::from_secs(1));
    send(2, 10., 1024. * 1024.);
    assert!(
        paint(&mut h) == before,
        "first frame jumped on a throughput scale change"
    );
    assert_eq!(h.label_text("performance-value"), "90.0%");
    assert_eq!(h.label_text("disk-response"), "2.50 ms");
    assert_eq!(h.label_text("stat-Read IOPS"), "1.0");
    assert!(h
        .tooltip("performance-meter")
        .unwrap()
        .contains("Active time"));
    clock::advance(Duration::from_millis(120));
    let middle = paint(&mut h);
    clock::advance(Duration::from_millis(300));
    let after = paint(&mut h);
    assert!(before != middle && middle != after && before != after);
    state.edit_settings(|s| s.motion = Motion::Off);
    send(3, 90., 1024.);
    assert!(
        paint(&mut h) == before,
        "disabled motion must settle immediately"
    );
}

#[test]
fn cluster_residency_holds_its_meter_width_and_replays_gaps() {
    use std::sync::Arc;
    use taskmanager_core::{
        telemetry::{CoreClass, CpuInfo, SensorInfo, SensorKind, SensorSample},
        MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let id = "cpu/residency/Performance";
    state.start_native(Arc::new(MachineInfo {
        cpu: CpuInfo {
            logical_cores: 2,
            core_classes: vec![
                CoreClass {
                    name: "Performance".into(),
                    logical_indices: vec![0],
                },
                CoreClass {
                    name: "Efficiency".into(),
                    logical_indices: vec![1],
                },
            ],
            ..Default::default()
        },
        sensors: vec![SensorInfo {
            id: id.into(),
            name: "Performance cluster active".into(),
            kind: SensorKind::Utilization,
        }],
        ..Default::default()
    }));
    state.set_page(Page::Processor);
    let sample = |generation, value| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.sensors.push(SensorSample {
            id: id.into(),
            kind: SensorKind::Utilization,
            value,
        });
        state.ingest(Arc::new(s));
    };
    sample(1, Reading::Value(1.));
    let mut h = Harness::with_state(state.clone());
    let width = h.rect("cluster-meter-0").width;
    assert!(!h.visible("cluster-meter-1"));
    h.click("status-record");
    sample(2, Reading::Value(100.));
    h.frame();
    assert_eq!(h.label_text("cluster-active-0"), "100.0%");
    assert_eq!(h.rect("cluster-meter-0").width, width);
    sample(3, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("cluster-active-0"), "Unavailable");
    assert_eq!(h.rect("cluster-meter-0").width, width);
    h.click("status-stop");
    h.click("status-play");
    for expected in ["1.0%", "100.0%", "Unavailable"] {
        assert_eq!(h.label_text("cluster-active-0"), expected);
        clock::advance(Duration::from_secs(1));
        state.tick_recorder();
        h.frame();
    }
}

#[test]
fn transfer_plots_follow_the_selected_theme() {
    use taskmanager_core::ThemeChoice;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    for id in [
        SeriesId::NetRx("en0".into()),
        SeriesId::DiskRead("disk0".into()),
    ] {
        state.show_performance(id);
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            state.set_theme(theme);
            h.frame();
            clock::advance(Duration::from_secs(1));
            h.frame();
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            // Sample an interior patch common to both rate charts, avoiding the legend.
            let light = pixels
                .as_chunks::<4400>()
                .0
                .iter()
                .skip(250)
                .take(75)
                .flat_map(|row| row[600 * 4..980 * 4].as_chunks::<4>().0.iter())
                .filter(|px| px[0] > 150)
                .count();
            assert_eq!(light > 75 * 380 / 2, theme == ThemeChoice::Light);
        }
    }
}

#[test]
fn live_thumbnails_preserve_a_device_press_across_samples() {
    use agg_gui::{Modifiers, MouseButton};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Performance);
    let mut h = Harness::with_state(state.clone());
    let button = h.rect("device-energy");
    let x = button.x + button.width / 2.;
    let y = h.size.height - button.y - button.height / 2.;
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.frame();
    h.app
        .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    h.frame();
    assert_eq!(state.device(), SeriesId::SystemPower);
}
