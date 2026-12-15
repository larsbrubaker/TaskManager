//! Exercise graph inspection through pointer events on a live, rebuilt view.
mod common;
#[path = "settings/neural.rs"]
mod neural;
#[path = "graph_inspection/sizes.rs"]
mod sizes;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{settings::Motion, AppState, Page};
#[test]
fn hovering_a_sample_changes_the_plot_only_and_tracks_new_samples() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
    });
    state.set_page(Page::Settings);
    for _ in 0..240 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    let r = h.rect("settings-preview-graph");
    let y = h.size.height - r.y - r.height / 2.;
    let x = r.x + r.width * 0.4;
    let render = |h: &mut Harness| {
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        fb.pixels_flipped()
    };
    let differs = |a: &[u8], b: &[u8]| {
        let start = (y as usize - 19) * 4400;
        let end = (y as usize + 20) * 4400;
        a[start..end]
            .iter()
            .zip(&b[start..end])
            .filter(|(a, b)| a != b)
            .count()
    };
    for choice in [
        "cpu", "memory", "disk", "network", "gpu", "npu", "energy", "thermals",
    ] {
        h.click(&format!("preview-{choice}"));
        let current = h.rect("settings-preview-graph");
        if choice == "gpu" {
            let memory = h.rect("settings-gpu-memory-plot");
            assert!(current.x + current.width < memory.x);
            assert_eq!(current.height, memory.height);
        } else {
            assert_eq!(current, r);
        }
        let base = render(&mut h);
        h.app.on_mouse_move(x, y);
        let hover = render(&mut h);
        assert!(
            differs(&base, &hover) > 1000,
            "no sample readout on {choice}"
        );
        if let Some(dir) = std::env::var_os("TM_INSPECT") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("inspect-{choice}.png")),
                agg_gui::screenshot::encode_png_rgba(&hover, 1100, 700).unwrap(),
            )
            .unwrap();
        }
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        let refreshed = render(&mut h);
        h.app.on_mouse_move(0., 0.);
        let cleared = render(&mut h);
        assert!(
            differs(&refreshed, &cleared) > 1000,
            "lost pointer on {choice} after refresh"
        );
        assert_eq!(h.rect("settings-preview-graph"), current);
    }
}
#[test]
fn summary_inspection_preserves_click_through_and_clears_on_window_exit() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = Motion::Off);
    for _ in 0..70 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(1242., 791.);
    h.frame();
    for name in ["cpu", "memory"] {
        let id = format!("summary-{name}-card");
        let r = h.rect(&id);
        let (x, y) = (r.x + 0.61 * r.width, h.size.height - r.y - r.height / 2.);
        let render = |h: &mut Harness| {
            h.frame();
            let mut fb = agg_gui::Framebuffer::new(1242, 791);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            fb.pixels_flipped()
        };
        h.app.on_mouse_move(x, y);
        let a = render(&mut h);
        h.app.on_mouse_move(x - 65., y);
        let b = render(&mut h);
        assert!(
            a.iter().zip(&b).filter(|(a, b)| a != b).count() > 1000,
            "missing {name} readout"
        );
        h.app.on_mouse_leave();
        let c = render(&mut h);
        h.app.on_mouse_move(0., 0.);
        assert!(c == render(&mut h));
        h.click(&id);
        assert_eq!(h.state.page(), Page::Performance);
        h.state.set_page(Page::Summary);
        clock::advance(Duration::from_millis(500));
        h.frame();
    }
}

#[test]
fn performance_inspects_main_charts_and_sensors_without_switching_devices() {
    use taskmanager_core::SeriesId;
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|p| p.motion = Motion::Off);
    for _ in 0..70 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    for (name, id) in [
        ("cpu", SeriesId::CpuTotal),
        ("memory", SeriesId::MemoryUsed),
        ("disk", SeriesId::DiskRead("disk0".into())),
        ("network", SeriesId::NetRx("en0".into())),
        ("hotspot", SeriesId::Hotspot),
        ("temperature", SeriesId::Sensor("cpu/die-1".into())),
        ("fan", SeriesId::Sensor("system/fan-0".into())),
    ] {
        state.show_performance(id);
        h.frame();
        let device = state.device();
        let render = |h: &mut Harness, x| {
            h.app.on_mouse_move(x, 266.);
            h.frame();
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            fb.pixels_flipped()
        };
        let a = render(&mut h, 755.);
        let b = render(&mut h, 871.);
        if let Some(dir) = std::env::var_os("TM_INSPECT") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("performance-{name}.png")),
                agg_gui::screenshot::encode_png_rgba(&b, 1100, 700).unwrap(),
            )
            .unwrap();
        }
        assert!(
            a.iter().zip(&b).filter(|(a, b)| a != b).count() > 1000,
            "missing {name} readout"
        );
        assert_eq!(device, state.device());
    }
}

#[test]
fn disk_cursor_tracks_operations_bytes_activity_and_latency_in_both_directions() {
    check_linked_plots(
        taskmanager_core::SeriesId::DiskRead("disk0".into()),
        [
            "disk-throughput-plot",
            "disk-iops-plot",
            "disk-activity-plot",
            "disk-response-plot",
            "disk-in-flight-plot",
        ],
    );
}

#[test]
fn gpu_cursor_tracks_utilization_memory_and_every_engine() {
    check_linked_plots(
        taskmanager_core::SeriesId::GpuUtil("gpu0".into()),
        [
            "gpu-util-plot",
            "gpu-memory-plot",
            "gpu-renderer-plot",
            "gpu-tiler-plot",
            "gpu-Decode-plot",
            "gpu-Encode-plot",
        ],
    );
}

fn check_linked_plots<const N: usize>(device: taskmanager_core::SeriesId, names: [&str; N]) {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.motion = Motion::Off);
    state.show_performance(device);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_linked(&mut h, names);
    if names.contains(&"disk-iops-plot") {
        h.size.height = 1000.;
        h.frame();
        assert_linked(
            &mut h,
            [
                "disk-iops-plot",
                "disk-response-plot",
                "disk-read-latency-plot",
                "disk-write-latency-plot",
            ],
        );
    }
}

#[test]
fn settings_links_throughput_with_packet_and_disk_operation_rates() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.motion = Motion::Off);
    state.set_page(taskmanager_core::Page::Settings);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    for (choice, companion) in [
        ("preview-network", "settings-network-packets-plot"),
        ("preview-disk", "settings-disk-iops-plot"),
    ] {
        h.click(choice);
        assert_linked(&mut h, ["settings-byte-plot", companion]);
    }
    h.click("preview-cpu");
    assert!(!h.visible("settings-disk-iops-plot"));
}

fn assert_linked<const N: usize>(h: &mut Harness, names: [&str; N]) {
    let height = h.size.height;
    let plots = names.map(|name| h.rect(name));
    assert!(plots.iter().all(|r| r.height > 60. && r.y > 70.));
    let mut render = |pos: Option<usize>| {
        let (x, y) = pos
            .map(|i| {
                let r = plots[i];
                (r.x + r.width * 0.69, height - r.y - r.height / 2.)
            })
            .unwrap_or((20., 20.));
        h.app.on_mouse_move(x, y);
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, height as u32);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        plots.map(|r| {
            let x = r.x as usize;
            pixels
                .as_chunks::<4400>()
                .0
                .iter()
                .skip((height - r.y - r.height) as usize)
                .take(r.height as usize)
                .flat_map(|line| line[x * 4..(x + r.width as usize) * 4].iter().copied())
                .collect::<Vec<_>>()
        })
    };
    let plain = render(None);
    for i in 0..N {
        let linked = render(Some(i));
        for j in 0..N {
            assert!(
                plain[j]
                    .iter()
                    .zip(&linked[j])
                    .filter(|(a, b)| a != b)
                    .count()
                    > 600,
                "missing readout on panel {j} from {i}"
            );
        }
        assert!(render(None) == plain);
    }
}

#[test]
fn disk_operations_replay_keeps_fractional_rates_idle_and_gaps_separate() {
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskSample},
        MachineInfo,
        Reading::{Unavailable, Value},
        SeriesId, Snapshot,
    };
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: "ssd".into(),
                name: "SSD".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.show_performance(SeriesId::DiskRead("ssd".into()));
    let sample = |generation, iops| {
        clock::advance(Duration::from_secs(1));
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        snapshot.disks.push(DiskSample {
            id: "ssd".into(),
            read_bps: Value(1000.),
            iops,
            ..Default::default()
        });
        state.ingest(snapshot.into());
    };
    sample(1, None);
    let mut h = Harness::with_state(state.clone());
    assert!(!h.visible("disk-iops-plot"));
    h.click("status-record");
    sample(2, Some([Value(0.), Value(3.5)]));
    h.frame();
    sample(3, None);
    h.frame();
    h.click("status-stop");
    assert!(state.replaying());
    assert_eq!(h.label_text("stat-Read IOPS"), "Unavailable");
    let id = SeriesId::DiskWriteIops("ssd".into());
    assert_eq!(
        state
            .telemetry()
            .unwrap()
            .history()
            .get(&id)
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        vec![Unavailable, Value(3.5), Unavailable]
    );
    h.click("status-play");
    assert!(!h.visible("disk-iops-plot"));
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("stat-Read IOPS"), "0.0");
    assert_eq!(h.label_text("stat-Write IOPS"), "3.5");
    assert!(!h.visible("disk-activity-plot"));
    state.edit_settings(|p| p.motion = Motion::Off);
    state.set_page(Page::Settings);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-disk");
    assert_eq!(
        h.tooltip("settings-event-unit").as_deref(),
        Some("Read IOPS  0.0 · Write IOPS  3.5")
    );
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert!(h.visible("settings-disk-iops-plot"));
    assert_eq!(
        h.tooltip("settings-event-unit").as_deref(),
        Some("Read IOPS  Unavailable · Write IOPS  Unavailable")
    );
    h.click("status-play");
    assert!(!h.visible("settings-disk-iops-plot"));
    assert!(h.visible("settings-preview-graph"));
}

#[test]
fn gpu_replay_separates_dedicated_and_unified_memory_even_after_a_gap() {
    use taskmanager_core::{
        telemetry::{GpuInfo, GpuSample},
        MachineInfo,
        Reading::{Unavailable, Unsupported, Value},
        SeriesId, Snapshot,
    };
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            gpus: vec![GpuInfo {
                id: "adapter".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.show_performance(SeriesId::GpuUtil("adapter".into()));
    let sample = |generation, memory_used, shared_used| {
        clock::advance(Duration::from_secs(1));
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        snapshot.gpus.push(GpuSample {
            id: "adapter".into(),
            util_pct: Value(50.),
            memory_used,
            shared_used,
            ..Default::default()
        });
        state.ingest(snapshot.into());
    };
    sample(1, Unsupported, None);
    let mut h = Harness::with_state(state.clone());
    assert!(!h.visible("gpu-memory-plot"));
    h.click("status-record");
    sample(2, Value(0), Some(Value(2048)));
    h.frame();
    assert!(h.visible("gpu-dedicated-plot") && h.visible("gpu-shared-plot"));
    sample(3, Unavailable, Some(Unavailable));
    h.frame();
    assert!(h.visible("gpu-shared-plot"));
    sample(4, Value(8192), None);
    h.frame();
    h.click("status-stop");
    assert!(state.replaying());
    assert!(h.visible("gpu-memory-plot"));
    assert!(!h.visible("gpu-shared-plot"));
    let data = state.telemetry().unwrap();
    let series = |id| data.history().get(&id).unwrap().iter().collect::<Vec<_>>();
    assert_eq!(
        series(SeriesId::GpuDedicated("adapter".into())),
        vec![Unavailable, Value(0.), Unavailable, Unavailable]
    );
    assert_eq!(
        series(SeriesId::GpuMemory("adapter".into())),
        vec![Unavailable, Unavailable, Unavailable, Value(8192.)]
    );
}

#[test]
fn neural_cursor_links_residency_and_watts_in_both_directions() {
    check_linked_plots(
        taskmanager_core::SeriesId::NpuActive("ane0".into()),
        ["npu-active-plot", "npu-power-plot"],
    );
}

#[test]
fn neural_power_requires_matching_units_and_unambiguous_ownership() {
    use taskmanager_core::{
        telemetry::{NpuInfo, NpuSample, SensorInfo, SensorKind, SensorSample},
        MachineInfo,
        Reading::{Unavailable, Value},
        SeriesId, Snapshot,
    };
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for (kind, count) in [
        (SensorKind::Power, 2),
        (SensorKind::Temperature, 1),
        (SensorKind::Power, 1),
    ] {
        let state = AppState::new();
        let id = "ane/power";
        let machine = MachineInfo {
            npus: (0..count)
                .map(|i| NpuInfo {
                    id: format!("ane{i}"),
                    name: "Neural Engine".into(),
                    cores: Default::default(),
                    blocks: Value(2),
                })
                .collect(),
            sensors: vec![SensorInfo {
                id: id.into(),
                name: "Neural Engine".into(),
                kind,
            }],
            ..Default::default()
        };
        state.start_native(machine.into());
        state.show_performance(SeriesId::NpuActive("ane0".into()));
        let sample = |generation, active_pct, watts| {
            clock::advance(Duration::from_secs(1));
            let mut s = Snapshot::new(clock::now());
            s.generation = generation;
            s.npus.push(NpuSample {
                id: "ane0".into(),
                active_pct,
            });
            s.sensors.push(SensorSample {
                id: id.into(),
                kind,
                value: watts,
            });
            state.ingest(s.into());
        };
        sample(1, Value(30.), Unavailable);
        let mut h = Harness::with_state(state.clone());
        assert!(h.visible("npu-active-plot"));
        assert!(!h.visible("npu-power-plot"));
        h.click("status-record");
        sample(2, Value(0.), Value(0.));
        h.frame();
        if count > 1 || kind != SensorKind::Power {
            assert!(!h.visible("npu-power-plot"));
            continue;
        }
        assert_eq!(h.label_text("npu-watts"), "0.00 W");
        sample(3, Value(60.), Value(1.25));
        h.frame();
        assert_eq!(h.label_text("npu-watts"), "1.25 W");
        sample(4, Unavailable, Unavailable);
        h.frame();
        h.click("status-stop");
        assert!(state.replaying());
        assert!(h.visible("npu-power-plot"));
        assert_eq!(h.label_text("npu-watts"), "Unavailable");
        assert_eq!(h.label_text("stat-Average"), "30.0%");
        assert_eq!(h.label_text("stat-Peak"), "60.0%");
    }
}

#[test]
fn linked_cursor_works_between_layout_and_first_paint_of_a_new_sample() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
    });
    state.show_performance(taskmanager_core::SeriesId::DiskRead("disk0".into()));
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    h.app.layout(h.size);
    let source = h.rect("disk-iops-plot");
    let target = h.rect("disk-throughput-plot");
    let inspect = |h: &mut Harness, x, y| {
        h.app.on_mouse_move(x, y);
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        fb.pixels_flipped()
            .as_chunks::<4400>()
            .0
            .iter()
            .skip((700. - target.y - target.height) as usize)
            .take(target.height as usize)
            .flat_map(|line| {
                line[target.x as usize * 4..(target.x + target.width) as usize * 4]
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>()
    };
    let x = source.x + source.width * 0.8;
    let y = 700. - source.y - source.height / 2.;
    let first = inspect(&mut h, x, y);
    let second = inspect(&mut h, x, y);
    let clear = inspect(&mut h, 0., 0.);
    assert!(second != clear);
    assert!(first == second, "missing linked cursor on first paint");
}

#[test]
fn network_cursor_tracks_bytes_and_packets_in_both_directions() {
    check_linked_plots(
        taskmanager_core::SeriesId::NetRx("en0".into()),
        ["network-throughput-plot", "network-packets-plot"],
    );
}

#[test]
fn settings_disk_timing_fades_in_place_and_links_percent_to_milliseconds() {
    disk_preview(
        taskmanager_core::language::Language::English,
        "TASKMANAGER_DISK_PREVIEW",
    );
}

#[test]
fn compact_spanish_disk_preview_keeps_all_three_labels() {
    disk_preview(
        taskmanager_core::language::Language::Spanish,
        "TASKMANAGER_DISK_SPANISH",
    );
}

fn disk_preview(language: taskmanager_core::language::Language, preview: &str) {
    use agg_gui::{Key, Modifiers};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.language = language);
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let step = |h: &mut Harness, ms| {
        clock::advance(Duration::from_millis(ms));
        h.frame();
    };
    h.frame();
    h.click("jump-graphs");
    step(&mut h, 450);
    h.click("preview-disk");
    step(&mut h, 250);
    let position = h.rect("pref-span");
    h.click("preview-disk-metric");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    step(&mut h, 85);
    assert!(h.visible("settings-byte-plot"));
    step(&mut h, 35);
    assert!(h.visible("settings-disk-response-plot"));
    assert!(!h.visible("settings-byte-plot"));
    step(&mut h, 110);
    assert_eq!(position, h.rect("pref-span"));
    assert!(h.label_text("settings-disk-activity").ends_with('%'));
    let activity = agg_gui::widget::find_widget_by_id(h.app.root(), "settings-disk-activity")
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<agg_gui::Label>()
        .unwrap();
    assert_eq!(activity.shown_text(), activity.text_str());
    assert!(h.label_text("settings-disk-response").ends_with(" ms"));
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    assert_linked(
        &mut h,
        [
            "settings-disk-activity-plot",
            "settings-disk-response-plot",
            "settings-disk-in-flight-plot",
        ],
    );
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("pref-compress");
    h.frame();
    assert!(h.label_text("settings-preview-range").contains(
        if language == taskmanager_core::language::Language::English {
            "compressed"
        } else {
            "comprimid"
        }
    ));
    for id in [
        "settings-disk-activity",
        "settings-disk-response",
        "settings-disk-in-flight",
    ] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str(), "{id}");
    }
    if let Some(path) = std::env::var_os(preview) {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.click("preview-network");
    h.click("preview-disk");
    assert!(h.visible("settings-disk-response-plot"));
    let before = h.rect("pref-span");
    h.click("preview-disk-metric");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.rect("pref-span"), before);
    for id in ["settings-disk-read-latency", "settings-disk-write-latency"] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert!(label.text_str().ends_with(" ms"));
        assert_eq!(label.shown_text(), label.text_str());
    }
    if let Some(prefix) = std::env::var_os("TASKMANAGER_LATENCY_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            format!("{}-{language:?}.png", prefix.to_string_lossy()),
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_linked(
        &mut h,
        [
            "settings-disk-read-latency-plot",
            "settings-disk-write-latency-plot",
        ],
    );
}

#[test]
fn response_only_drive_keeps_gaps_and_returns_to_throughput_on_rewind() {
    use agg_gui::{Key, Modifiers};
    use taskmanager_core::{
        telemetry::{DiskInfo, DiskSample},
        MachineInfo, Reading, Snapshot,
    };
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    let id = "drive:0";
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: id.into(),
                name: "System".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let sample = |generation, response_ms| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: id.into(),
            read_bps: Reading::Value(2048.),
            response_ms,
            ..Default::default()
        });
        state.ingest(s.into());
    };
    sample(1, Reading::Unavailable);
    let mut h = Harness::with_state(state.clone());
    h.frame();
    h.click("jump-graphs");
    h.click("preview-disk");
    assert!(!h.visible("preview-disk-metric"));
    h.click("status-record");
    sample(2, Reading::Value(1.25));
    h.frame();
    h.click("preview-disk-metric");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(
        h.label_text("settings-disk-response"),
        "Response time  1.25 ms"
    );
    assert!(!h.visible("settings-disk-activity-plot"));
    sample(3, Reading::Unavailable);
    h.frame();
    h.click("status-stop");
    assert!(state.replaying());
    assert_eq!(
        h.label_text("settings-disk-response"),
        "Response time  Unavailable"
    );
    h.click("status-play");
    assert!(!h.visible("preview-disk-metric"));
    assert!(h.visible("settings-read"));
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert!(h.visible("preview-disk-metric"));
    assert!(h.visible("settings-read"));
}
