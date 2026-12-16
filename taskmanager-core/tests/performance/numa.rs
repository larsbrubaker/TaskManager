//! NUMA topology, linked inspection and historical samples.
use super::*;

#[test]
fn numa_charts_use_real_node_ids_and_follow_replay() {
    use std::sync::Arc;
    use taskmanager_core::{telemetry::CoreSample, MachineInfo, Reading, Snapshot};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo::default();
    machine.cpu.logical_cores = 4;
    machine.cpu.frequency_driver = Reading::Value("intel_pstate".into());
    machine.cpu.governor = Reading::Value("performance, powersave".into());
    machine.cpu.power_preference = Reading::Value("balance_performance".into());
    machine.cpu.numa_nodes = vec![9, 2, 9, 2];
    machine.cpu.brand = Reading::Value("NUMA test fixture".to_string());
    state.start_native(Arc::new(machine));
    state.show_performance(SeriesId::CpuTotal);
    let sample = |generation, readings: [Reading<f32>; 4]| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.cpu.total_pct = readings
            .iter()
            .copied()
            .map(Reading::into_value)
            .sum::<Option<f32>>()
            .map(|total| total / 4.)
            .into();
        s.cpu.kernel_pct = s.cpu.total_pct.map(|v| v * 0.2);
        s.cpu.per_cpu = readings
            .map(|util_pct| CoreSample {
                util_pct,
                kernel_pct: util_pct.map(|v| v * 0.2),
            })
            .to_vec();
        state.ingest(Arc::new(s));
    };
    for generation in 1..60 {
        let t = generation as f32;
        let a = 28. + 16. * (t * 0.32).sin();
        let b = 62. + 20. * (t * 0.15).cos();
        sample(generation, [a, b, a + 3., b - 3.].map(Reading::Value));
        clock::advance(Duration::from_secs(1));
    }
    let mut readings = [10., 0., 40., 80.].map(Reading::Value);
    sample(60, readings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_eq!(h.label_text("stat-Frequency driver"), "intel_pstate");
    assert_eq!(h.label_text("stat-Governor"), "performance, powersave");
    assert_eq!(h.label_text("stat-Power preference"), "balance_performance");
    assert!(h.visible("cpu-numa"));
    assert!(!h.visible("cpu-classes"));
    let stats = h.rect("stat-Utilization");
    h.click("cpu-numa");
    assert_eq!(h.rect("stat-Utilization"), stats);
    assert_eq!(h.label_text("numa-rate-2"), "40.0%");
    assert_eq!(h.label_text("numa-rate-9"), "25.0%");
    assert_eq!(h.label_text("numa-rate-2-caption"), "Node 2   ·   2 CPUs");
    assert_eq!(
        h.tooltip("numa-rate-9-caption").as_deref(),
        Some("Logical CPUs · 0, 2")
    );
    assert!(h.rect("numa-rate-2").x < h.rect("numa-rate-9").x);
    let plot = h.rect("numa-rate-9-plot");
    h.app
        .on_mouse_move(plot.x + plot.width - 3., 700. - plot.y - plot.height / 2.);
    h.frame();
    assert_eq!(h.label_text("cpu-probe-name"), "Node 9");
    assert_eq!(h.label_text("cpu-probe-usage"), "25.0%");
    assert_eq!(h.label_text("cpu-probe-kernel"), "Kernel  5.0%");
    assert_eq!(h.label_text("numa-rate-2"), "40.0%");
    h.app.on_mouse_move(20., 20.);
    h.frame();
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_eq!(h.label_text("numa-rate-2-caption"), "Nodo 2   ·   2 CPUs");
    h.size = Size::new(1180., 940.);
    h.frame();
    assert!(h.rect("stat-Governor").y > 40.);
    assert!((h.rect("stat-NUMA nodes").y - h.rect("stat-Governor").y).abs() < 4.);
    assert_eq!(
        h.tooltip("stat-Power preference").as_deref(),
        Some("balance_performance")
    );
    if let Some(path) = std::env::var_os("TASKMANAGER_NUMA_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1180, 940);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1180, 940).unwrap(),
        )
        .unwrap();
    }
    h.size = Size::new(1100., 700.);
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::English);
    h.frame();
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    readings[3] = Reading::Unavailable;
    sample(61, readings);
    h.frame();
    assert_eq!(h.label_text("numa-rate-2"), "Unavailable");
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("stat-Power preference"), "balance_performance");
    assert_eq!(h.label_text("numa-rate-2"), "40.0%");
    clock::advance(Duration::from_secs(2));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("numa-rate-2"), "Unavailable");
    h.click("cpu-mode");
    assert!(h.visible("core-3"));
}

#[test]
fn numa_view_requires_a_complete_multi_node_mapping() {
    use taskmanager_core::telemetry::CpuInfo;
    let cpu = CpuInfo {
        logical_cores: 2,
        ..Default::default()
    };
    let legacy = serde_json::to_value(cpu).unwrap();
    assert!(legacy.get("numa_nodes").is_none());
    assert!(legacy.get("frequency_driver").is_none());
    assert!(legacy.get("governor").is_none());
    assert!(legacy.get("power_preference").is_none());
    let mut cpu: CpuInfo = serde_json::from_value(legacy).unwrap();
    assert_eq!(cpu.numa_count(), 0);
    cpu.numa_nodes = vec![3];
    assert_eq!(cpu.numa_count(), 0);
    assert!(cpu.numa_groups().is_empty());
    cpu.numa_nodes.push(3);
    assert_eq!(cpu.numa_count(), 1);
    assert_eq!(cpu.numa_groups()[&3], [0, 1]);
}

#[test]
fn compact_numa_preserves_node_names_and_probe_when_a_member_is_missing() {
    use taskmanager_core::{
        language::Language, settings::Motion, telemetry::CoreSample, MachineInfo, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    let mut machine = MachineInfo::default();
    machine.cpu.logical_cores = 80;
    machine.cpu.numa_nodes = [vec![2; 64], vec![9; 16]].concat();
    state.start_native(machine.into());
    state.edit_settings(|s| {
        s.language = Language::Spanish;
        s.motion = Motion::Off;
    });
    state.show_performance(SeriesId::CpuTotal);
    for generation in 1..=60 {
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.cpu.total_pct = Reading::Value(35.);
        sample.cpu.per_cpu = (0..80)
            .map(|i| {
                if i == 12 && generation == 60 {
                    return CoreSample::default();
                }
                let t = generation as f32;
                let v = if i < 64 {
                    38. + 18. * (t * 0.33).sin()
                } else {
                    62. + 25. * (t * 0.19).cos()
                };
                CoreSample {
                    util_pct: Reading::Value(v),
                    kernel_pct: Reading::Value(v * 0.23),
                }
            })
            .collect();
        state.ingest(sample.into());
        clock::advance(Duration::from_secs(1));
    }
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("cpu-numa");
    let plot = h.rect("numa-rate-2-plot");
    h.app
        .on_mouse_move(plot.x + plot.width - 4., 600. - plot.y - plot.height / 2.);
    h.frame();
    if let Some(path) = std::env::var_os("TASKMANAGER_NODE_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(h.label_text("cpu-probe-name"), "Nodo 2");
    for id in [
        "numa-rate-2-caption",
        "numa-rate-9-caption",
        "cpu-probe-age",
    ] {
        assert_eq!(h.property(id, "ellipsis_active"), "false", "{id}");
    }
    assert!(h.tooltip("numa-rate-2-caption").unwrap().ends_with("0–63"));
    assert_eq!(plot, h.rect("numa-rate-2-plot"));
    assert_eq!(h.label_text("numa-rate-2"), "No disponible");
    assert_eq!(h.label_text("cpu-probe-kernel"), "Núcleo  No disponible");
    assert_eq!(h.label_text("cpu-probe-age"), "Última muestra");
    assert_eq!(h.label_text("performance-subtitle"), "80 CPUs");
    for font in [
        taskmanager_core::settings::DisplayFont::NotoSans,
        taskmanager_core::settings::DisplayFont::CascadiaCode,
    ] {
        h.state.edit_settings(|s| s.display_font = font);
        h.frame();
        assert_eq!(
            h.property("cpu-probe-name", "ellipsis_active"),
            "false",
            "{font:?}"
        );
        let kernel = h.rect("cpu-probe-kernel");
        assert!(
            kernel.x + kernel.width <= plot.x + plot.width + 2.,
            "{font:?} {kernel:?}"
        );
    }
    h.app.on_mouse_move(10., 10.);
    h.size = Size::new(1100., 700.);
    h.frame();
    let left = h.rect("numa-rate-2-plot");
    let right = h.rect("numa-rate-9-plot");
    assert!(left.x < right.x && left.y == right.y);
    h.size = Size::new(800., 600.);
    h.frame();
    assert!(h.rect("numa-rate-2-plot").y > h.rect("numa-rate-9-plot").y);
}
