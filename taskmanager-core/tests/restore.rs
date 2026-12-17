//! Navigation preferences across application launches.
mod common;
use agg_gui::{clock, ui_thread};
use common::Harness;
use taskmanager_core::{settings::SettingsStore, AppState, Page};

#[derive(Clone, Default)]
struct Profile(std::rc::Rc<std::cell::RefCell<Option<String>>>);
impl SettingsStore for Profile {
    fn load(&self) -> Result<Option<String>, String> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, json: &str) -> Result<(), String> {
        self.0.replace(Some(json.to_owned()));
        Ok(())
    }
}

#[test]
fn new_profiles_show_cores_and_restore_the_selected_cpu_view_device_and_page() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let profile = Profile::default();
    let launch = || {
        let state = AppState::new();
        state.load_settings(Box::new(profile.clone()), None);
        state.start_interactive_demo();
        state
    };
    let state = launch();
    state.set_page(Page::Performance);
    let mut h = Harness::with_state(state);
    h.frame();
    assert!(h.visible("core-0-plot"));
    let short = h.rect("core-0-plot").height;
    h.size.height += 240.;
    h.frame();
    assert!(h.rect("core-0-plot").height > short + 30.);
    h.click("cpu-overall");
    let state = launch();
    assert_eq!(state.page(), Page::Performance);
    let mut h = Harness::with_state(state);
    h.frame();
    assert!(!h.visible("core-0-plot"));
    h.state
        .show_performance(taskmanager_core::SeriesId::MemoryUsed);
    let restored = launch();
    assert_eq!(restored.device(), taskmanager_core::SeriesId::MemoryUsed);
    restored.set_page(Page::Processes);
    assert_eq!(launch().page(), Page::Processes);
    let forced = AppState::new();
    forced.load_settings_with_page(Box::new(profile.clone()), None, Some(Page::Summary));
    assert_eq!(forced.page(), Page::Summary);
    forced.edit_settings(|s| s.dashed = true);
    assert_eq!(launch().page(), Page::Processes);
    forced.set_page(Page::Recorder);
    assert_eq!(launch().page(), Page::Recorder);
}

#[test]
fn hovered_core_keeps_scrolling_between_samples() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Performance);
    let mut h = Harness::with_state(state);
    let r = h.rect("core-0-plot");
    h.app
        .on_mouse_move(r.x + r.width / 2., h.size.height - r.y - r.height / 2.);
    let mut previous = None;
    for step in 1..=10 {
        clock::advance(std::time::Duration::from_millis(100));
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(h.size.width as u32, h.size.height as u32);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let crop = fb
            .pixels_flipped()
            .chunks_exact(h.size.width as usize * 4)
            .skip((h.size.height - r.y - r.height) as usize)
            .take(r.height as usize)
            .flat_map(|row| {
                row[r.x as usize * 4..(r.x + r.width) as usize * 4]
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>();
        assert!(previous.as_ref() != Some(&crop), "frozen at {step}00 ms");
        previous = Some(crop);
    }
}

#[test]
fn settings_opens_at_the_saved_graph_and_adapter_without_a_scroll_or_fade() {
    use agg_gui::{Key, Modifiers};
    let _time = clock::scoped_virtual(None);
    for floating in [false, true] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let profile = Profile::default();
        let start = || {
            let state = AppState::new();
            state.enable_desktop(None);
            state.load_settings(Box::new(profile.clone()), None);
            state.start_interactive_demo();
            state
        };
        let state = start();
        state.set_page(Page::Performance);
        state.edit_settings(|s| s.floating_settings = floating);
        state.open_settings();
        let mut h = Harness::with_state(state);
        let settle = |h: &mut Harness| {
            clock::advance(std::time::Duration::from_millis(500));
            h.frame();
        };
        settle(&mut h);
        h.click("jump-graphs");
        settle(&mut h);
        h.click("preview-device");
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        h.app.on_key_down(Key::Enter, Modifiers::default());
        settle(&mut h);
        let cpu = h.label_text("settings-cpu");
        assert_eq!(h.property("preview-device", "selected"), "1");
        h.click("preview-network");
        settle(&mut h);
        h.click("preview-device");
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        h.app.on_key_down(Key::Enter, Modifiers::default());
        settle(&mut h);
        let adapter = h.tooltip("settings-receive").unwrap();
        assert_eq!(h.property("preview-device", "selected"), "1");
        let top = h.rect("pref-smooth").y;
        drop(h);
        let saved = profile.load().unwrap();
        let restored = start();
        if floating {
            assert_eq!(restored.page(), Page::Performance);
            restored.open_settings();
        } else {
            assert_eq!(restored.page(), Page::Settings);
        }
        let mut h = Harness::with_state(restored);
        assert_eq!(h.rect("pref-smooth").y, top);
        assert_eq!(h.tooltip("settings-receive").as_ref(), Some(&adapter));
        settle(&mut h);
        assert_eq!(h.rect("pref-smooth").y, top);
        assert_eq!(saved, profile.load().unwrap());
        h.click("preview-cpu");
        settle(&mut h);
        assert_eq!(h.property("preview-device", "selected"), "1");
        assert_eq!(h.label_text("settings-cpu"), cpu);
        h.click("preview-network");
        settle(&mut h);
        assert_eq!(h.tooltip("settings-receive").as_ref(), Some(&adapter));
        h.app.on_key_down(Key::Escape, Modifiers::default());
        h.frame();
        assert_eq!(h.state.page(), Page::Performance);
    }
}

#[test]
fn escape_from_restored_settings_returns_to_the_last_page() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let profile = Profile::default();
    let state = AppState::new();
    state.load_settings(Box::new(profile.clone()), None);
    state.set_page(Page::Users);
    state.open_settings();
    let restored = AppState::new();
    restored.load_settings(Box::new(profile), None);
    let mut h = Harness::with_state(restored);
    h.app
        .on_key_down(agg_gui::Key::Escape, agg_gui::Modifiers::default());
    h.frame();
    assert_eq!(h.state.page(), Page::Users);
}

#[test]
fn saved_processor_waits_for_the_first_cpu_delta_without_replacing_a_new_choice() {
    use taskmanager_core::{telemetry::CoreSample, Reading, Snapshot};
    let _time = clock::scoped_virtual(None);
    for override_choice in [false, true] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let profile = Profile::default();
        profile.save(r#"{"page":"settings","motion":"Off","settings_page":{"section":"Graphs","preview":"preview-cpu","source":"core:1"}}"#).unwrap();
        let state = AppState::new();
        state.load_settings(Box::new(profile), None);
        state.start_native(Default::default());
        let sample = |generation| {
            let mut s = Snapshot::new(clock::now());
            s.generation = generation;
            s.memory.used = Reading::Value(100);
            if generation > 1 {
                s.cpu.per_cpu = vec![
                    CoreSample {
                        util_pct: Reading::Value(25.),
                        kernel_pct: Reading::Value(8.)
                    };
                    2
                ];
            }
            state.ingest(s.into());
        };
        sample(1);
        let mut h = Harness::with_state(state.clone());
        if override_choice {
            h.click("preview-memory");
        }
        clock::advance(std::time::Duration::from_secs(1));
        sample(2);
        h.frame();
        if override_choice {
            assert!(h.visible("settings-memory"));
            // The explicit tab switch wins while the first delta is pending.
            // Returning later should still find the original saved source.
            h.click("preview-cpu");
        }
        assert!(h.label_text("settings-cpu").starts_with("CPU 1 "));
    }
}

#[test]
fn restored_section_uses_its_name_when_desktop_controls_change_the_order() {
    use agg_gui::{Key, Modifiers};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let profile = Profile::default();
    let state = AppState::new();
    state.load_settings(Box::new(profile.clone()), None);
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state);
    // Window and About can share the same scroll limit on the web.
    h.app.on_key_down(Key::End, Modifiers::default());
    h.frame();
    h.app.on_key_down(Key::PageUp, Modifiers::default());
    h.frame();
    drop(h);
    let restored = AppState::new();
    restored.enable_desktop(None);
    restored.load_settings(Box::new(profile.clone()), None);
    let mut h = Harness::with_state(restored);
    h.app.on_key_down(Key::PageUp, Modifiers::default());
    h.frame();
    let saved: serde_json::Value = serde_json::from_str(&profile.load().unwrap().unwrap()).unwrap();
    assert_eq!(saved["settings_page"]["section"], "Desktop");
}

#[test]
fn retired_disk_page_falls_back_to_summary_without_losing_preferences() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let profile = Profile::default();
    profile
        .save(r#"{"page":"disk-space","smooth":false,"spacing":"Px8"}"#)
        .unwrap();
    let state = AppState::new();
    state.load_settings(Box::new(profile), None);
    assert_eq!(state.page(), Page::Summary);
    assert!(!state.settings().smooth);
    assert_eq!(
        state.settings().spacing,
        taskmanager_core::settings::Spacing::Px8
    );
    assert!(Page::from_id("disk-space").is_none());
    assert_eq!(Page::SIDEBAR.last(), Some(&Page::Benchmarks));
}
