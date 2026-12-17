//! Exercise live recorder charts, scale transitions and frozen replay.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::{sync::Arc, time::Duration};
use taskmanager_core::{AppState, MachineInfo, Page, Reading, Snapshot};

#[test]
fn a_new_power_peak_does_not_jump_at_the_sample_boundary() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    state.set_page(Page::Recorder);
    let sample = |generation, watts| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.system_w = Reading::Value(watts);
        state.ingest(Arc::new(s));
    };
    for i in 1..=60 {
        sample(i, 6.);
        clock::advance(Duration::from_secs(1));
    }
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let panel = |h: &mut Harness| {
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        let title = h.rect("flight-value-3");
        let start = (706. - title.y) as usize;
        pixels
            .as_chunks::<4400>()
            .0
            .iter()
            .skip(start)
            .take(130)
            .flat_map(|line| line[680 * 4..1080 * 4].iter().copied())
            .collect::<Vec<_>>()
    };
    let before = panel(&mut h);
    assert_eq!(h.label_text("flight-value-3"), "6.0 W");
    sample(61, 60.);
    let start = panel(&mut h);
    assert_eq!(h.label_text("flight-value-3"), "60.0 W");
    assert!(
        before == start,
        "the graph and its strip should start on the old scale"
    );
    clock::advance(Duration::from_millis(170));
    let middle = panel(&mut h);
    clock::advance(Duration::from_millis(240));
    let end = panel(&mut h);
    assert!(middle != before && middle != end && end != before);
}

#[test]
fn media_and_per_unit_strips_replay_the_recorded_sample() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Recorder);
    let mut h = Harness::with_state(state.clone());
    h.click("flight-record");
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    h.frame();
    assert_eq!(h.label_text("flight-title-3"), "Media engines");
    assert!(h.visible("flight-core-9"));
    assert!(h.visible("flight-gpu-tiler"));
    assert!(h.visible("flight-gpu-Decode"));
    let value = h.label_text("flight-value-3");
    let data = state.telemetry().unwrap();
    let peak = data.latest().unwrap().gpus[0]
        .queues
        .values()
        .copied()
        .reduce(f32::max)
        .unwrap();
    assert_eq!(value, format!("{peak:.1} %"));
    drop(data);
    h.click("flight-record");
    clock::advance(Duration::from_secs(3));
    state.tick_demo();
    h.frame();
    assert_eq!(h.label_text("flight-value-3"), value);
    assert!(h.visible("flight-core-9"));
    state.edit_settings(|prefs| prefs.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert_eq!(h.label_text("flight-title-3"), "Motores multimedia");
}

#[test]
fn video_measurements_do_not_confuse_missing_and_idle_during_replay() {
    use taskmanager_core::telemetry::{EngineClass, GpuSample};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    state.set_page(Page::Recorder);
    let sample = |generation, value: Option<f32>| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.system_w = Reading::Value(8.);
        let mut gpu = GpuSample {
            id: "test".into(),
            util_pct: Reading::Value(81.),
            ..Default::default()
        };
        gpu.queues.insert(EngineClass::Graphics, 81.);
        if let Some(n) = value {
            gpu.queues.insert(EngineClass::Video, n);
        }
        s.gpus.push(gpu);
        state.ingest(Arc::new(s));
    };
    sample(1, None);
    let mut h = Harness::with_state(state.clone());
    assert_eq!(h.label_text("flight-title-3"), "System power");
    h.click("flight-record");
    sample(2, Some(0.));
    h.frame();
    assert_eq!(h.label_text("flight-value-3"), "0.0 %");
    sample(3, None);
    h.frame();
    assert_eq!(h.label_text("flight-value-3"), "Unavailable");
    h.click("flight-record");
    h.click("status-play");
    assert_eq!(h.label_text("flight-title-3"), "Media engines");
    assert_eq!(h.label_text("flight-value-3"), "Unavailable");
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    assert_eq!(h.label_text("flight-value-3"), "0.0 %");
}

fn recorded(samples: usize) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Recorder);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("flight-record");
    for _ in 1..samples {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    h.frame();
    h.click("flight-record");
    h
}

#[test]
fn dragging_during_playback_pauses_and_keeps_the_thumb_captured() {
    use agg_gui::MouseButton;
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(21);
    h.click("flight-play");
    let r = h.rect("flight-scrub");
    if let Some(path) = std::env::var_os("TASKMANAGER_REPLAY_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    assert!(r.width > 100., "{r:?}");
    let y = 700. - r.y - r.height / 2.;
    let x = r.x + r.width * 0.25;
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, MouseButton::Left, Default::default());
    h.frame();
    assert_eq!(h.property("flight-play", "label"), "Play");
    let first = h.label_text("status-time");
    h.app.on_mouse_move(r.x + r.width * 0.75, y);
    h.frame();
    assert_ne!(h.label_text("status-time"), first);
    h.app.on_mouse_move(r.x + r.width + 10., y);
    h.app.on_mouse_up(
        r.x + r.width + 10.,
        y,
        MouseButton::Left,
        Default::default(),
    );
    h.frame();
    assert_eq!(h.label_text("status-time"), "00:00:20.00");
}

#[test]
fn stepping_and_changing_speed_preserve_position_and_follow_navigation() {
    use agg_gui::{Key, Modifiers};
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(6);
    h.click("flight-prev");
    assert_eq!(h.label_text("status-time"), "00:00:04.00");
    h.click("flight-next");
    assert_eq!(h.label_text("status-time"), "00:00:05.00");
    h.click("flight-play");
    clock::advance(Duration::from_millis(600));
    h.click("flight-speed");
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    let tick = |h: &mut Harness, ms| {
        clock::advance(Duration::from_millis(ms));
        h.state.tick_recorder();
        h.frame();
    };
    tick(&mut h, 199);
    assert_eq!(h.label_text("status-time"), "00:00:00.00");
    tick(&mut h, 1);
    assert_eq!(h.label_text("status-time"), "00:00:01.00");
    h.state.set_page(Page::Summary);
    tick(&mut h, 1000);
    assert_eq!(h.label_text("status-time"), "00:00:03.00");
    h.state.set_page(Page::Recorder);
    h.frame();
    h.click("flight-prev");
    assert_eq!(h.label_text("status-time"), "00:00:02.00");
    assert_eq!(h.property("flight-play", "label"), "Play");
    tick(&mut h, 2000);
    assert_eq!(h.label_text("status-time"), "00:00:02.00");
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert_eq!(
        h.tooltip("flight-next").as_deref(),
        Some("Muestra siguiente")
    );
    assert!(h.rect("flight-scrub").width > 100.);
    let end = h.rect("flight-record");
    assert!(end.x + end.width <= h.size.width);
}

fn point(h: &Harness, panel: usize, age: usize) -> (f64, f64) {
    let r = h.rect(&format!("flight-plot-{panel}"));
    // CPU, accelerator and memory plots share a 34-point percentage gutter.
    let x = common::sample_x(h, r.width - 6. - 34., age);
    (r.x + 3. + 34. + x, h.size.height - r.y - r.height * 0.5)
}

#[test]
fn recorder_hover_links_all_panels_and_click_seeks_to_that_sample() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(80);
    let draw = |h: &mut Harness| {
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        fb.pixels_flipped()
    };
    h.app.on_mouse_move(0., 0.);
    let plain = draw(&mut h);
    let (x, y) = point(&h, 5, 12);
    h.app.on_mouse_move(x, y);
    let linked = draw(&mut h);
    assert_eq!(h.label_text("status-time"), "00:01:19.00");
    for slot in 0..6 {
        let r = h.rect(&format!("flight-plot-{slot}"));
        let start = (700. - r.y - r.height) as usize;
        let changed = (start..start + r.height as usize)
            .map(|line| {
                let i = 4 * (line * 1100 + r.x as usize);
                let j = i + 4 * r.width as usize;
                plain[i..j]
                    .iter()
                    .zip(&linked[i..j])
                    .filter(|(a, b)| a != b)
                    .count()
            })
            .sum::<usize>();
        assert!(changed > 200, "no marker on panel {slot}");
    }
    h.app.on_mouse_leave();
    assert!(plain == draw(&mut h));
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert_eq!(h.label_text("status-time"), "00:01:07.00");
    assert_eq!(h.state.telemetry().unwrap().generation(), 68);
    h.state.set_page(Page::Summary);
    h.frame();
    assert_eq!(h.label_text("status-time"), "00:01:07.00");
}

#[test]
fn recorder_click_ignores_empty_history_and_stops_active_playback() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(12);
    let click = |h: &mut Harness, age| {
        let (x, y) = point(h, 0, age);
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.frame();
    };
    h.click("flight-play");
    clock::advance(Duration::from_secs(6));
    h.state.tick_recorder();
    h.frame();
    click(&mut h, 20);
    assert_eq!(h.property("flight-play", "label"), "Pause");
    click(&mut h, 2);
    assert_eq!(h.property("flight-play", "label"), "Play");
    assert_eq!(h.label_text("status-time"), "00:00:04.00");
}

fn press_plot(h: &mut Harness, (x, y): (f64, f64)) {
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
}

#[test]
fn compressed_column_seeks_to_its_newest_sample() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(80);
    h.state.edit_settings(|p| p.compress = true);
    h.frame();
    // Column 17 groups ages 18 and 19 for this capture.
    let xy = point(&h, 0, 17);
    press_plot(&mut h, xy);
    assert_eq!(h.label_text("status-time"), "00:01:01.00");
}

#[test]
fn fixed_pitch_seek_preserves_irregular_sample_times() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Arc::new(MachineInfo::default()));
    state.set_page(Page::Recorder);
    state.edit_settings(|p| p.spacing = taskmanager_core::settings::Spacing::Px8);
    let sample = |generation, delay| {
        clock::advance(Duration::from_millis(delay));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.power.system_w = Reading::Value(5.);
        state.ingest(Arc::new(s));
    };
    sample(1, 0);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("flight-record");
    sample(2, 1350);
    sample(3, 5200);
    sample(4, 110);
    h.frame();
    let r = h.rect("flight-plot-0");
    let xy = (r.x + r.width - 3. - 16., 700. - r.y - r.height / 2.);
    press_plot(&mut h, xy);
    assert_eq!(state.telemetry().unwrap().generation(), 4);
    h.click("flight-record");
    press_plot(&mut h, xy);
    assert_eq!(h.label_text("status-time"), "00:00:01.35");
    assert_eq!(state.telemetry().unwrap().generation(), 2);
}

#[test]
fn fast_replay_finishes_a_slide_before_the_next_sample_even_after_late_delivery() {
    use agg_gui::{Key, Modifiers};
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(12);
    h.click("flight-speed");
    for _ in 0..2 {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    h.click("flight-play");
    let first = plot(&mut h, 1000);
    let moving = plot(&mut h, 320);
    assert_eq!(h.label_text("status-time"), "00:00:05.00");
    let settled = plot(&mut h, 175);
    assert!(moving != settled);
    assert!(first != moving, "late frame restarted from zero");
    h.click("flight-play");
    assert!(settled == plot(&mut h, 0), "pause caused the chart to jump");
}

#[test]
fn click_to_seek_works_on_a_fresh_replay_frame_before_paint() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(30);
    h.click("flight-play");
    clock::advance(Duration::from_secs(10));
    h.state.tick_recorder();
    h.app.layout(h.size);
    let hit = point(&h, 0, 3);
    press_plot(&mut h, hit);
    assert_eq!(h.property("flight-play", "label"), "Play");
    assert_eq!(h.label_text("status-time"), "00:00:07.00");
}

#[test]
fn compact_replay_keeps_transport_accessible_and_slider_mounted() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_trace_files(|_| panic!("unexpected file operation"));
    state.edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    state.set_page(Page::Recorder);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("flight-record");
    for _ in 1..120 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    h.frame();
    h.click("flight-record");
    if let Some(path) = std::env::var_os("TASKMANAGER_COMPACT_REPLAY") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.mark("flight-scrub");
    for width in [800., 960., 1100., 800.] {
        h.size.width = width;
        h.frame();
        let scrub = h.rect("flight-scrub");
        assert!(scrub.width >= 100., "{width} {scrub:?}");
        for id in [
            "flight-mode",
            "flight-prev",
            "flight-play",
            "flight-next",
            "flight-speed",
            "flight-count",
            "flight-replay",
            "flight-record",
            "flight-open",
            "flight-save",
        ] {
            let r = h.rect(id);
            assert!(r.width > 20. && r.x + r.width <= width - 10., "{id} {r:?}");
        }
        for i in 0..6 {
            let graph = h.rect(&format!("flight-plot-{i}"));
            assert!(graph.height >= 45., "{i} {graph:?}");
        }
        assert!(h.is_marked("flight-scrub"));
    }
    h.click("flight-prev");
    assert_eq!(h.label_text("status-time"), "00:01:58.00");
    assert_eq!(h.label_text("status-text"), "119 / 120");
    h.click("flight-scrub");
    assert_ne!(h.label_text("status-time"), "00:01:58.00");
    assert!(h.is_marked("flight-scrub"));
    h.click("flight-replay");
    assert!(!h.visible("flight-scrub"));
}

fn plot(h: &mut Harness, ms: u64) -> Vec<u8> {
    clock::advance(Duration::from_millis(ms));
    h.state.tick_recorder();
    h.frame();
    let r = h.rect("flight-plot-0");
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
    fb.pixels_flipped()
        .as_chunks::<4400>()
        .0
        .iter()
        .skip((700. - r.y - r.height).ceil() as usize)
        .take(r.height as usize - 1)
        .flat_map(|row| {
            row[r.x.ceil() as usize * 4..(r.x + r.width) as usize * 4]
                .iter()
                .copied()
        })
        .collect::<Vec<_>>()
}

#[test]
fn replay_end_settles_after_transport_stops_but_manual_steps_are_immediate() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(12);
    h.click("flight-play");
    plot(&mut h, 10000);
    assert_eq!(h.label_text("status-time"), "00:00:10.00");
    let start = plot(&mut h, 1000);
    assert_eq!(h.label_text("status-time"), "00:00:11.00");
    assert_eq!(h.property("flight-play", "label"), "Play");
    let mid = plot(&mut h, 100);
    let end = plot(&mut h, 300);
    assert!(start != mid && mid != end);
    assert!(end == plot(&mut h, 500));
    h.click("flight-prev");
    h.click("flight-next");
    assert!(plot(&mut h, 0) == end);
}

#[test]
fn settings_preview_changes_resource_even_if_replay_steps_back_during_the_fade() {
    let _time = clock::scoped_virtual(None);
    let mut h = recorded(3);
    h.state.set_page(Page::Settings);
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(450));
    h.frame();
    h.mark("pref-smooth");
    assert!(h.visible("settings-cpu"));
    let last = h.state.telemetry().unwrap().generation();
    h.click("preview-memory");
    clock::advance(Duration::from_millis(120));
    h.click("status-scrub");
    assert_eq!(h.state.telemetry().unwrap().generation(), last - 1);
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert!(h.visible("settings-memory"));
    assert!(!h.visible("settings-cpu"));
    assert!(h.is_marked("pref-smooth"));
}

#[test]
fn performance_tracks_device_selection_and_a_backward_seek_in_the_same_frame() {
    let _time = clock::scoped_virtual(None);
    let mut h = recorded(3);
    h.state.set_page(Page::Performance);
    h.frame();
    let center = |id: &str, h: &Harness| {
        let r = h.rect(id);
        r.y + r.height / 2.
    };
    assert_eq!(center("device-marker", &h), center("device-cpu", &h));
    h.state
        .show_performance(taskmanager_core::SeriesId::MemoryUsed);
    h.click("status-scrub");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(center("device-marker", &h), center("device-memory", &h));
}

#[test]
fn resource_colors_apply_to_live_and_replayed_meter_strips() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Recorder);
    state.edit_settings(|prefs| prefs.motion = taskmanager_core::settings::Motion::Off);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("flight-record");
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    for (page, replay) in [
        (Page::Recorder, false),
        (Page::Recorder, true),
        (Page::Performance, true),
    ] {
        if page == Page::Performance {
            state.set_page(page);
        } else if replay {
            h.click("flight-record");
        }
        use taskmanager_core::ThemeChoice::{Dark, Light};
        for (theme, colored) in [(Light, false), (Light, true), (Dark, false), (Dark, true)] {
            state.set_theme(theme);
            state.edit_settings(|prefs| prefs.colored = colored);
            h.frame();
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            let names: &[&str] = if page == Page::Performance {
                &["performance-meter"]
            } else {
                &[
                    "flight-core-0",
                    "flight-gpu-tiler",
                    "flight-gpu-Decode",
                    "flight-meter-5",
                ]
            };
            for name in names {
                let r = h.rect(name);
                let y = (700. - r.y - r.height / 2.) as usize;
                let start = (y * 1100 + r.x as usize) * 4;
                let (row, _) = pixels[start..start + r.width as usize * 4].as_chunks::<4>();
                // Even a zero reading should have visible unlit segments.
                assert!(
                    row.iter().any(|p| p[1].abs_diff(row[0][1]) > 10),
                    "{name} is blank"
                );
                let tinted = row
                    .iter()
                    .any(|p| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]) > 14);
                assert_eq!(tinted, colored, "{name} replay={replay}");
            }
        }
    }
}

#[test]
fn replay_hover_keeps_scrolling_and_click_uses_the_last_visible_frame() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(30);
    h.click("flight-play");
    plot(&mut h, 10_000);
    let plain = plot(&mut h, 1_040);
    let hit = point(&h, 5, 3);
    h.app.on_mouse_move(hit.0, hit.1);
    let linked = plot(&mut h, 0);
    assert!(plain != linked, "CPU plot should show the linked marker");
    h.app.on_mouse_leave();
    assert!(
        plain == plot(&mut h, 0),
        "hover jumped to the end of the slide"
    );
    h.app.on_mouse_move(hit.0, hit.1);
    assert!(linked == plot(&mut h, 0));
    // The fourth sample back still occupies the third tick. Input can arrive
    // after the transition duration while the screen shows this early frame.
    clock::advance(Duration::from_millis(400));
    press_plot(&mut h, hit);
    assert_eq!(h.label_text("status-time"), "00:00:07.00");
    assert_eq!(h.property("flight-play", "label"), "Play");
}

#[test]
fn hovering_a_compressed_replay_preserves_motion_and_stationary_bucket_targets() {
    let _clock = clock::scoped_virtual(None);
    let mut h = recorded(90);
    h.state.edit_settings(|p| p.compress = true);
    h.frame();
    h.click("flight-play");
    plot(&mut h, 77_000);
    let plain = plot(&mut h, 1_040);
    // The first 15 columns slide. The next bucket absorbs the incoming
    // sample, so the third pair (samples 58 and 59) stays at column 17.
    let hit = point(&h, 5, 17);
    h.app.on_mouse_move(hit.0, hit.1);
    let linked = plot(&mut h, 0);
    h.app.on_mouse_leave();
    assert!(plain == plot(&mut h, 0), "compressed plots jumped");
    h.app.on_mouse_move(hit.0, hit.1);
    assert!(linked != plot(&mut h, 50), "compressed plots stopped");
    press_plot(&mut h, hit);
    assert_eq!(h.label_text("status-time"), "00:00:59.00");
}
