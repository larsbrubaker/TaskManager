//! Exercise interval changes through Settings and the reactive demo clock.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{AppState, Page};

fn select(h: &mut Harness, key: Key, steps: usize) {
    h.click("pref-interval");
    for _ in 0..steps {
        h.app.on_key_down(key.clone(), Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    h.state.tick_demo();
}

#[test]
fn graph_interval_rearms_sleeping_demo_and_preserves_history() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.property("pref-interval", "selected"), "1");
    let tick = |ms, generation| {
        clock::advance(Duration::from_millis(ms));
        ui_thread::invoke_pending_actions();
        state.tick_demo();
        let data = state.telemetry().unwrap();
        assert_eq!(data.generation(), generation);
        assert_eq!(data.history().samples_recorded(), generation);
    };
    select(&mut h, Key::ArrowDown, 4);
    tick(4599, 1);
    tick(1, 2);
    select(&mut h, Key::ArrowUp, 5);
    let due = clock::now() + Duration::from_millis(500);
    assert!(ui_thread::next_due().is_some_and(|next| next <= due));
    tick(499, 2);
    tick(1, 3);
    select(&mut h, Key::ArrowDown, 1);
    tick(999, 3);
    tick(1, 4);
}

#[test]
fn saved_interval_warms_one_minute_and_legacy_profiles_keep_one_second() {
    use taskmanager_core::settings::{SampleInterval, Settings};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let legacy: Settings = serde_json::from_str(r#"{"smooth":false}"#).unwrap();
    assert_eq!(legacy.interval, SampleInterval::One);
    for (interval, samples) in [(SampleInterval::Half, 121), (SampleInterval::Five, 13)] {
        let state = AppState::new();
        state.edit_settings(|s| s.interval = interval);
        let json = serde_json::to_string(&state.settings()).unwrap();
        let saved: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(saved.interval, interval);
        state.start_interactive_demo();
        let data = state.telemetry().unwrap();
        assert_eq!(data.generation(), samples);
        assert_eq!(data.latest().unwrap().elapsed, interval.duration());
    }
}

#[test]
fn recording_preserves_irregular_intervals_across_changes_to_live_sampling() {
    use taskmanager_core::settings::SampleInterval;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    let mut h = Harness::with_state(state.clone());
    h.click("status-record");
    for interval in [SampleInterval::Half, SampleInterval::Three] {
        state.edit_settings(|s| s.interval = interval);
        state.tick_demo();
        clock::advance(interval.duration());
        state.tick_demo();
        h.frame();
    }
    h.click("status-stop");
    state.edit_settings(|s| s.interval = SampleInterval::One);
    h.click("status-play");
    for (delay, generation) in [(499, 1), (1, 2), (2999, 2), (1, 3)] {
        clock::advance(Duration::from_millis(delay));
        state.tick_demo();
        h.frame();
        assert_eq!(state.telemetry().unwrap().generation(), generation);
    }
}

#[test]
fn status_dot_pulses_once_per_live_sample_and_respects_motion_off() {
    use taskmanager_core::settings::{Motion, SampleInterval};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let dot = |h: &mut Harness| {
        h.frame();
        let r = h.rect("status-dot");
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let x = (r.x + r.width / 2.) as usize;
        let y = (700. - r.y - r.height / 2.) as usize;
        fb.pixels_flipped()
            .as_chunks::<4400>()
            .0
            .iter()
            .skip(y - 10)
            .take(20)
            .flat_map(|line| line[4 * (x - 10)..4 * (x + 10)].iter().copied())
            .collect::<Vec<_>>()
    };
    clock::advance(Duration::from_millis(600));
    let resting = dot(&mut h);
    clock::advance(Duration::from_millis(400));
    state.tick_demo();
    clock::advance(Duration::from_millis(70));
    assert!(resting != dot(&mut h));
    state.edit_settings(|s| {
        s.interval = SampleInterval::Half;
        s.motion = Motion::Off;
    });
    assert!(resting == dot(&mut h));
    assert!(h.tooltip("status-dot").unwrap().contains("500 ms"));
    clock::advance(Duration::from_millis(430));
    state.tick_demo();
    assert!(resting == dot(&mut h));
}
