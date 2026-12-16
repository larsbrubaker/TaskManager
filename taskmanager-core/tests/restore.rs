//! Navigation preferences across application launches.
mod common;
use agg_gui::{clock, ui_thread};
use common::Harness;
use taskmanager_core::{settings::SettingsStore, AppState, Page};

#[test]
fn new_profiles_show_cores_and_restore_the_selected_cpu_view_device_and_page() {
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
