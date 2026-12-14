//! System load is a fractional level with independent time horizons.
//! It can exceed the processor count and stays distinct from queue depth.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, Size};
use common::Harness;
use taskmanager_core::{settings::Motion, AppState, Page, SeriesId, Snapshot};
#[test]
fn load_average_history_reaches_both_views_and_keeps_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
    });
    state.show_performance(SeriesId::CpuTotal);
    let push = |generation, load: Option<[f32; 3]>| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        let mut json = serde_json::to_value(s).unwrap();
        assert!(json.get("load_average").is_none());
        if let Some(values) = load {
            json["load_average"] = serde_json::json!(values);
        }
        let snapshot: Snapshot = serde_json::from_value(json).unwrap();
        state.ingest(snapshot.into());
    };
    push(1, None);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(860., 620.);
    h.frame();
    assert!(!h.visible("load-average-plot"));
    push(2, Some([0., 4.25, 132.5]));
    h.frame();
    assert!(h.visible("load-average-plot"));
    assert_eq!(h.label_text("load-1"), "1 min  0.00");
    assert_eq!(h.label_text("load-5"), "5 min  4.25");
    assert_eq!(h.label_text("load-15"), "15 min  132.50");
    assert!(!h.visible("cpu-demand"));
    push(3, None);
    h.frame();
    assert_eq!(h.label_text("load-5"), "5 min  —");
    state.set_page(Page::Settings);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-device");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("settings-load-1"), "1 min  —");
    push(4, Some([1.25, 2.75, 3.5]));
    h.frame();
    assert_eq!(h.label_text("settings-load-1"), "1 min  1.25");
    assert_eq!(h.label_text("settings-load-15"), "15 min  3.50");
    assert!(!h.visible("settings-kernel"));
    assert_eq!(state.device(), SeriesId::CpuTotal);
}

#[test]
fn a_bad_period_leaves_a_gap_across_the_whole_measurement() {
    use taskmanager_core::{
        telemetry::HistoryStore,
        Reading::{Unavailable, Value},
    };
    let mut store = HistoryStore::new(6);
    let mut s = Snapshot::new(clock::now());
    for load in [
        None,
        Some([0., 1., 2.]),
        Some([f32::INFINITY, 1., 2.]),
        Some([0., -1., 2.]),
        None,
        Some([2., 1., 0.]),
    ] {
        s.load_average = load;
        store.record(&s);
    }
    for (minutes, first, last) in [(1, 0., 2.), (5, 1., 1.), (15, 2., 0.)] {
        let history = store.get(&SeriesId::LoadAverage(minutes)).unwrap();
        assert_eq!(
            history.iter().collect::<Vec<_>>(),
            [
                Unavailable,
                Value(first),
                Unavailable,
                Unavailable,
                Unavailable,
                Value(last)
            ]
        );
    }
}

#[test]
fn recorded_load_levels_follow_replay_in_the_compact_settings_preview() {
    use std::time::Duration;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.motion = Motion::Off;
        p.compress = true;
        p.language = taskmanager_core::language::Language::Spanish;
    });
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("jump-graphs");
    let count = h
        .property("preview-device", "options")
        .parse::<usize>()
        .unwrap();
    h.click("preview-device");
    // The scheduler follows load average at the end of the picker.
    for _ in 1..count - 1 {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    let read = |h: &mut Harness| {
        ["settings-load-1", "settings-load-5", "settings-load-15"].map(|id| h.label_text(id))
    };
    let mut samples = vec![read(&mut h)];
    h.click("status-record");
    for _ in 0..8 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        h.frame();
        samples.push(read(&mut h));
    }
    assert_ne!(samples.first(), samples.last());
    h.click("status-stop");
    h.click("status-play");
    for expected in samples {
        assert_eq!(read(&mut h), expected);
        clock::advance(Duration::from_secs(1));
        state.tick_recorder();
        h.frame();
    }
}
