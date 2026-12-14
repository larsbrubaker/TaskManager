//! GPU memory meters animate only between comparable readings.
use super::*;
use taskmanager_core::{
    settings::Motion,
    telemetry::{GpuInfo, GpuSample},
    MachineInfo,
    Reading::{Unavailable, Value},
    Snapshot,
};

#[test]
fn old_traces_leave_the_shared_limit_unknown() {
    let gpu = GpuSample {
        shared_used: Some(Value(1024)),
        ..Default::default()
    };
    let mut json = serde_json::to_value(&gpu).unwrap();
    assert!(json.get("shared_limit").is_none());
    assert_eq!(
        serde_json::from_value::<GpuSample>(json.clone()).unwrap(),
        gpu
    );
    json["shared_limit"] = serde_json::json!(16u64 << 30);
    let new: GpuSample = serde_json::from_value(json).unwrap();
    assert_eq!(new.shared_limit, Some(16u64 << 30));
    assert_eq!(new.shared_used, gpu.shared_used);
}

#[test]
fn shared_meter_eases_only_across_samples_with_the_same_limit() {
    use agg_gui::{widget::find_widget_by_id_mut, Framebuffer, GfxCtx};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(
        MachineInfo {
            gpus: vec![GpuInfo {
                id: "a".into(),
                name: "Adapter".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.show_performance(SeriesId::GpuUtil("a".into()));
    let send = |generation, used, limit| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.gpus.push(GpuSample {
            id: "a".into(),
            util_pct: Value(50.),
            memory_used: Value(1 << 30),
            memory_total: Value(4 << 30),
            shared_used: Some(used),
            shared_limit: limit,
            ..Default::default()
        });
        state.ingest(s.into());
    };
    let paint = |h: &mut Harness| {
        h.frame();
        let meter = find_widget_by_id_mut(h.app.root_mut(), "gpu-shared-meter").unwrap();
        let mut fb = Framebuffer::new(600, 20);
        meter.paint(&mut GfxCtx::new(&mut fb));
        (fb.pixels_flipped(), meter.next_draw_deadline().is_some())
    };
    let limit = Some(16 << 30);
    send(1, Value(0), limit);
    let mut h = Harness::with_state(state.clone());
    let (zero, moving) = paint(&mut h);
    assert!(!moving);
    assert_eq!(h.label_text("gpu-shared-percent"), "0.0%");
    send(2, Value(12 << 30), limit);
    assert!(paint(&mut h) == (zero.clone(), true));
    clock::advance(Duration::from_millis(110));
    let (middle, moving) = paint(&mut h);
    assert!(moving && middle != zero);
    clock::advance(Duration::from_millis(250));
    let (full, moving) = paint(&mut h);
    assert!(!moving && full != middle && full != zero);
    assert_eq!(h.label_text("gpu-shared-percent"), "75.0%");
    send(3, Unavailable, limit);
    let (blank, moving) = paint(&mut h);
    assert!(!moving && blank != zero);
    assert_eq!(h.label_text("gpu-shared-percent"), "—");
    send(4, Value(12 << 30), limit);
    assert!(paint(&mut h) == (full, false));
    send(5, Value(2 << 30), Some(8 << 30));
    assert!(!paint(&mut h).1);
    assert_eq!(h.label_text("gpu-shared-percent"), "25.0%");
    state.edit_settings(|p| p.motion = Motion::Off);
    send(6, Value(0), Some(8 << 30));
    assert!(paint(&mut h) == (zero, false));
    send(7, Value(9 << 30), Some(8 << 30));
    assert!(paint(&mut h) == (blank, false));
    assert_eq!(h.label_text("stat-Shared memory"), "9.0 GB / 8.0 GB");
    send(8, Value(0), None);
    h.frame();
    assert!(!h.visible("gpu-shared-meter"));
    assert_eq!(h.label_text("stat-Shared memory"), "0 B");
}
