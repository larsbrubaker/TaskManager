//! Cache and free-list balances are optional in older recordings.
use super::*;

#[test]
fn cache_plot_requires_a_reported_subset_and_preserves_trace_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    sample.memory.cached = Value(2 << 30);
    let mut json = serde_json::to_value(sample).unwrap();
    let push = |json: &serde_json::Value, generation| {
        let mut sample: Snapshot = serde_json::from_value(json.clone()).unwrap();
        sample.generation = generation;
        state.ingest(sample.into());
    };
    assert!(json["memory"].get("purgeable").is_none());
    push(&json, 1);
    h.frame();
    assert!(!h.visible("cache-plot"));
    json["memory"]["purgeable"] = serde_json::json!(Value(0u64));
    push(&json, 2);
    h.frame();
    assert_eq!(h.label_text("cache-total"), "Cached  2.0 GB");
    assert_eq!(h.label_text("cache-purgeable"), "Purgeable  0 B");
    json["memory"]["purgeable"] = serde_json::json!(Value(512u64 << 20));
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("cache-purgeable"), "Purgeable  512.0 MB");
    json["memory"].as_object_mut().unwrap().remove("purgeable");
    push(&json, 4);
    h.frame();
    assert_eq!(h.label_text("cache-purgeable"), "Purgeable  Unavailable");
    assert_eq!(h.label_text("cache-total"), "Cached  2.0 GB");
}

#[test]
fn free_pages_require_both_readings_and_preserve_zero_and_missing_samples() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let mut sample = Snapshot::new(clock::now());
    sample.memory.total = Value(16 << 30);
    sample.memory.used = Value(8 << 30);
    sample.memory.available = Value(10 << 30);
    let mut json = serde_json::to_value(sample).unwrap();
    assert!(json["memory"].get("free_pages").is_none());
    let push = |h: &mut Harness, json: &serde_json::Value, generation| {
        let mut sample: Snapshot = serde_json::from_value(json.clone()).unwrap();
        sample.generation = generation;
        state.ingest(sample.into());
        h.frame();
    };
    push(&mut h, &json, 1);
    assert!(!h.visible("free-pages-plot"));
    json["memory"]["free_pages"] =
        serde_json::json!({"free":Value(128u64<<20),"speculative":Unavailable::<u64>});
    push(&mut h, &json, 2);
    assert!(!h.visible("free-pages-plot"));
    json["memory"]["free_pages"]["speculative"] = serde_json::json!(Value(0u64));
    push(&mut h, &json, 3);
    assert_eq!(h.label_text("pages-free"), "Free  128.0 MB");
    assert_eq!(h.label_text("pages-speculative"), "Speculative  0 B");
    json["memory"].as_object_mut().unwrap().remove("free_pages");
    push(&mut h, &json, 4);
    assert_eq!(h.label_text("pages-free"), "Free  Unavailable");
    assert_eq!(
        h.label_text("pages-speculative"),
        "Speculative  Unavailable"
    );
    assert_eq!(
        state
            .telemetry()
            .unwrap()
            .history()
            .get(&SeriesId::SpeculativeBytes)
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Unavailable, Unavailable, Value(0.), Unavailable]
    );
}

#[test]
fn composition_needs_app_and_wired_readings_and_never_infers_a_missing_component() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.show_performance(SeriesId::MemoryUsed);
    let mut h = Harness::with_state(state.clone());
    let push = |generation, app, wired, compressed| {
        let mut sample = Snapshot::new(clock::now());
        sample.generation = generation;
        sample.memory.total = Value(16 << 30);
        sample.memory.used = Value(8 << 30);
        sample.memory.app = app;
        sample.memory.wired = wired;
        sample.memory.compressed = compressed;
        state.ingest(sample.into());
    };
    push(1, Unavailable, Value(2 << 30), Unavailable);
    h.frame();
    assert!(!h.visible("composition-plot"));
    push(2, Value(6 << 30), Value(2 << 30), Unavailable);
    h.frame();
    assert_eq!(h.label_text("composition-app"), "App memory  6.0 GB");
    assert!(!h.visible("composition-compressed"));
    push(3, Value(4 << 30), Value(1 << 30), Value(0));
    h.frame();
    assert_eq!(h.label_text("composition-compressed"), "Compressed  0 B");
    push(4, Unavailable, Value(1 << 30), Unavailable);
    h.frame();
    assert_eq!(h.label_text("composition-app"), "App memory  Unavailable");
    assert_eq!(h.label_text("composition-wired"), "Wired  1.0 GB");
    assert_eq!(
        h.label_text("composition-compressed"),
        "Compressed  Unavailable"
    );
}
