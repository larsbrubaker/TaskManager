//! A profile change must update both kinds of Settings panel in place.
mod common;
use agg_gui::{clock, ui_thread, ComboBox, Key, Modifiers, ToggleSwitch};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{format::TemperatureUnit, AppState, Page};

fn control<'a, T: 'static>(h: &'a Harness, id: &str) -> &'a T {
    agg_gui::widget::find_widget_by_id(h.app.root(), id)
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref()
        .unwrap()
}

#[test]
fn external_edits_preserve_open_menus_and_update_mounted_preferences() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for floating in [false, true] {
        let state = AppState::new();
        state.start_demo();
        state.set_page(Page::Summary);
        state.edit_settings(|s| s.floating_settings = floating);
        let mut h = Harness::with_state(state);
        h.frame();
        h.click("settings-button");
        clock::advance(Duration::from_millis(400));
        h.frame();
        h.mark("pref-smooth");
        h.mark("pref-temperature");
        h.click("pref-temperature");
        h.state.edit_settings(|s| {
            s.smooth = false;
            s.temperature = TemperatureUnit::Fahrenheit;
        });
        h.frame();
        let menu = control::<ComboBox>(&h, "pref-temperature");
        assert!(menu.is_open());
        assert_eq!(menu.selected(), 0);
        h.app.on_key_down(Key::Escape, Modifiers::default());
        h.frame();
        assert!(h.is_marked("pref-temperature") && h.is_marked("pref-smooth"));
        assert_eq!(control::<ComboBox>(&h, "pref-temperature").selected(), 1);
        assert!(!control::<ToggleSwitch>(&h, "pref-smooth").is_on());
        h.click("jump-graphs");
        clock::advance(Duration::from_millis(400));
        h.frame();
        h.click("pref-smooth");
        assert!(h.state.settings().smooth);
    }
}

#[test]
fn synchronized_switch_glides_and_reverses_from_the_painted_position() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state);
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(500));
    h.frame();
    h.app.on_mouse_move(0., 0.);
    let frame = |h: &mut Harness, ms| {
        clock::advance(Duration::from_millis(ms));
        h.app.layout(h.size);
        let width = h.size.width as usize;
        let mut fb = agg_gui::Framebuffer::new(width as u32, h.size.height as u32);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let r = h.rect("pref-smooth");
        let start = ((r.y + r.height / 2.) as usize * width + r.x as usize) * 4;
        fb.pixels()[start..start + r.width as usize * 4].to_vec()
    };
    let on = frame(&mut h, 200);
    h.state.edit_settings(|s| s.smooth = false);
    assert_eq!(frame(&mut h, 0), on);
    let mid = frame(&mut h, 60);
    assert_ne!(mid, on);
    h.state.edit_settings(|s| s.smooth = true);
    assert_eq!(frame(&mut h, 0), mid);
    assert_eq!(frame(&mut h, 160), on);
    h.state.edit_settings(|s| s.smooth = false);
    frame(&mut h, 0);
    let off = frame(&mut h, 160);
    assert_ne!(off, mid);
    assert_ne!(off, on);
    assert_eq!(frame(&mut h, 300), off);

    use taskmanager_core::settings::Motion;
    h.state.edit_settings(|s| {
        s.motion = Motion::Fps30;
        s.smooth = true;
    });
    assert_eq!(frame(&mut h, 0), off);
    assert_eq!(frame(&mut h, 15), off);
    let moving = frame(&mut h, 19);
    assert_ne!(moving, off);
    assert_ne!(moving, on);
    h.state.edit_settings(|s| s.motion = Motion::Off);
    assert_eq!(frame(&mut h, 0), on);
    h.click("pref-smooth");
    h.app.on_mouse_move(0., 0.);
    assert_eq!(frame(&mut h, 0), off);
    assert_eq!(frame(&mut h, 160), off);
}

#[test]
fn platform_motion_default_handles_missing_storage_without_overriding_saved_choices() {
    use taskmanager_core::settings::{Motion, Settings, SettingsStore};
    struct Store(Result<Option<String>, String>);
    impl SettingsStore for Store {
        fn defaults(&self) -> Settings {
            Settings {
                motion: Motion::Off,
                ..Settings::default()
            }
        }
        fn load(&self) -> Result<Option<String>, String> {
            self.0.clone()
        }
        fn save(&self, _: &str) -> Result<(), String> {
            panic!("loading preferences must not write them")
        }
    }
    for (profile, motion, warning) in [
        (Ok(None), Motion::Off, false),
        (Err("Blocked".into()), Motion::Off, true),
        (Ok(Some("invalid".into())), Motion::Off, true),
        (
            Ok(Some(r#"{"motion":"Fps120"}"#.into())),
            Motion::Fps120,
            false,
        ),
        (
            Ok(Some(r#"{"motion":"Fps60"}"#.into())),
            Motion::Fps60,
            false,
        ),
    ] {
        let state = AppState::new();
        state.load_settings(Box::new(Store(profile)), None);
        assert_eq!(state.settings().motion, motion);
        assert_eq!(state.settings_notice().is_some(), warning);
    }
}

#[test]
fn matching_motion_survives_unrelated_edits_and_rechecks_the_system_on_reload() {
    use std::{cell::RefCell, rc::Rc};
    use taskmanager_core::settings::{Motion, Settings, SettingsStore};
    struct Store(Rc<RefCell<Option<String>>>, Motion);
    impl SettingsStore for Store {
        fn defaults(&self) -> Settings {
            Settings::system_defaults(self.1 == Motion::Off)
        }
        fn load(&self) -> Result<Option<String>, String> {
            Ok(self.0.borrow().clone())
        }
        fn save(&self, text: &str) -> Result<(), String> {
            self.0.replace(Some(text.into()));
            Ok(())
        }
    }
    let saved = Rc::new(RefCell::new(None));
    let start = |rate| {
        let state = AppState::new();
        state.load_settings(Box::new(Store(saved.clone(), rate)), None);
        state
    };
    let state = start(Motion::Off);
    state.edit_settings(|p| p.smooth = false);
    let state = start(Motion::Fps60);
    assert!(!state.settings().smooth);
    assert_eq!(state.settings().motion, Motion::Fps60);
    state.edit_settings(|p| p.motion = Motion::Fps120);
    assert_eq!(start(Motion::Off).settings().motion, Motion::Fps120);
}

#[test]
fn motion_hint_updates_without_closing_the_menu_and_off_can_be_pinned() {
    use taskmanager_core::settings::Motion;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.set_reduced_motion(true);
    state.edit_settings(|p| p.follow_system_motion = true);
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.frame();
    assert!(h.label_text("motion-hint").contains("Reduced motion is on"));
    h.mark("pref-motion");
    h.click("pref-motion");
    state.set_reduced_motion(false);
    h.frame();
    assert!(h.label_text("motion-hint").contains("60 fps"));
    assert!(h.is_marked("pref-motion"));
    assert!(control::<ComboBox>(&h, "pref-motion").is_open());
    state.set_reduced_motion(true);
    h.frame();
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(!state.settings().follow_system_motion);
    assert_eq!(state.settings().motion, Motion::Off);
    let version = state.settings_version();
    state.set_reduced_motion(false);
    assert_eq!(state.settings_version(), version);
    assert_eq!(state.settings().motion, Motion::Off);
    h.click("pref-motion");
    h.app.on_key_down(Key::ArrowUp, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
    assert!(state.settings().follow_system_motion);
    assert_eq!(state.settings().motion, Motion::Fps60);
    assert!(h.label_text("motion-hint").contains("60 fps"));
}

#[test]
fn close_hint_tracks_the_actual_return_path_without_moving_the_switch() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.enable_desktop(None);
    state.start_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state);
    h.click("jump-window");
    clock::advance(Duration::from_millis(450));
    h.frame();
    let switch = h.rect("pref-hide");
    assert_eq!(h.label_text("close-hint"), "Closing quits TaskManager.");
    h.click("pref-hide");
    assert_eq!(
        h.label_text("close-hint"),
        "Closing minimizes the window and keeps sampling."
    );
    h.state
        .edit_settings(|p| p.tray = taskmanager_core::settings::MeterIcon::Cpu);
    h.frame();
    assert!(h.label_text("close-hint").contains("minimizes"));
    h.state.set_tray_restorable(true);
    h.frame();
    assert_eq!(
        h.label_text("close-hint"),
        "Closing hides the window. Reopen it from the tray menu."
    );
    assert_eq!(h.rect("pref-hide"), switch);
    h.state.set_tray_restorable(false);
    h.frame();
    assert!(h.label_text("close-hint").contains("minimizes"));
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert!(h.label_text("close-hint").contains("minimiza"));
}

#[test]
fn shortcut_failure_offers_one_retry_and_keeps_the_switch_in_place() {
    use taskmanager_core::{language::Language, settings::Motion};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for floating in [false, true] {
        let state = AppState::new();
        state.enable_desktop(None);
        state.start_demo();
        state.edit_settings(|p| {
            p.floating_settings = floating;
            p.motion = if floating { Motion::Off } else { Motion::Fps60 };
        });
        state.show_settings();
        let mut h = Harness::with_state(state.clone());
        h.size = agg_gui::Size::new(800., 600.);
        clock::advance(Duration::from_millis(500));
        h.frame();
        h.click("jump-desktop");
        clock::advance(Duration::from_millis(500));
        h.frame();
        let position = h.rect("pref-shortcut");
        h.mark("pref-shortcut");
        h.click("pref-shortcut");
        assert!(h.label_text("shortcut-hint").contains("Registering"));
        let mut handle = None;
        let saved = state.settings();
        let version = state.settings_version();
        let error = "Control + Shift + Escape unavailable · OS error 42";
        state.sync_global_shortcut(&mut handle, || Err(error.into()));
        h.frame();
        assert_eq!(state.settings_notice().as_deref(), Some(error));
        assert_eq!(h.tooltip("shortcut-hint").as_deref(), Some(error));
        assert!(!h.visible("settings-error"));
        assert_eq!(h.rect("pref-shortcut"), position);
        assert!(h.is_marked("pref-shortcut"));
        h.mark("retry-shortcut");
        state.sync_global_shortcut(&mut handle, || panic!("retry only on request"));
        state.tick_demo();
        h.frame();
        assert!(h.is_marked("retry-shortcut"));
        h.click("retry-shortcut");
        assert!(!h.visible("retry-shortcut"));
        assert_eq!(state.settings_notice(), None);
        state.sync_global_shortcut(&mut handle, || Ok(42));
        state.sync_global_shortcut(&mut handle, || panic!("already registered"));
        h.frame();
        assert_eq!(handle, Some(42));
        assert!(h.label_text("shortcut-hint").contains("Active"));
        assert_eq!(state.settings(), saved);
        assert_eq!(state.settings_version(), version);
        assert!(h.is_marked("pref-shortcut"));
        assert_eq!(h.rect("pref-shortcut"), position);
        h.click("pref-shortcut");
        // Two changes before a shell pass must not register the same key twice.
        h.click("pref-shortcut");
        state.sync_global_shortcut(&mut handle, || panic!("still held"));
        h.frame();
        assert_eq!(handle, Some(42));
        assert!(h.label_text("shortcut-hint").contains("Active"));
        h.click("pref-shortcut");
        state.sync_global_shortcut(&mut handle, || panic!("disabled"));
        assert!(handle.is_none());
        state.edit_settings(|s| {
            s.language = Language::Spanish;
            s.global_shortcut = true;
        });
        state.sync_global_shortcut(&mut handle, || Err(error.into()));
        h.frame();
        assert_eq!(
            h.tooltip("shortcut-hint").as_deref(),
            Some("Control + Mayús + Esc no disponible · OS error 42")
        );
        assert_eq!(h.property("retry-shortcut", "label"), "Reintentar");
        let retry = h.rect("retry-shortcut");
        assert!(retry.x + retry.width < h.rect("pref-shortcut").x);
        let hint = control::<agg_gui::Label>(&h, "shortcut-hint");
        assert_eq!(hint.shown_text(), "Atajo no disponible.");
        if let Some(dir) = std::env::var_os("TASKMANAGER_SHORTCUT_PREVIEW") {
            clock::advance(Duration::from_millis(400));
            h.frame();
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&dir).join(format!("shortcut-{floating}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        h.click("retry-shortcut");
        h.click("pref-shortcut");
        state.sync_global_shortcut(&mut handle, || panic!("cancelled before sync"));
        assert!(!h.visible("retry-shortcut"));
    }
}

#[test]
fn floating_settings_stays_reachable_through_host_resize_without_losing_the_visit() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.enable_desktop(None);
    state.start_demo();
    state.edit_settings(|p| p.floating_settings = true);
    state.show_settings();
    let mut h = Harness::with_state(state);
    let bounds = |h: &Harness| {
        agg_gui::widget::find_widget_by_type(h.app.root(), "Window")
            .unwrap()
            .bounds()
    };
    let initial = bounds(&h);
    let original = h.size;
    h.click("jump-desktop");
    clock::advance(Duration::from_millis(450));
    h.frame();
    h.mark("pref-shortcut");
    for (width, height) in [
        (800., 600.),
        (720., 500.),
        (895., 620.),
        (original.width, original.height),
    ] {
        h.size = agg_gui::Size::new(width, height);
        h.frame();
        let panel = bounds(&h);
        assert!(
            panel.x >= 0.
                && panel.y >= 0.
                && panel.x + panel.width <= width
                && panel.y + panel.height <= height,
            "{panel:?}"
        );
        assert!(h.is_marked("pref-shortcut"));
        let switch = h.rect("pref-shortcut");
        assert!(switch.x + switch.width <= width && switch.y > 0.);
    }
    assert_eq!(bounds(&h), initial);

    // A deliberate adjustment in the smaller host supersedes the old bounds.
    h.size = agg_gui::Size::new(800., 600.);
    h.frame();
    let w = bounds(&h);
    let x = w.x + w.width - 2.;
    let y = 600. - w.y - w.height / 2.;
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app.on_mouse_move(x - 100., y);
    h.app
        .on_mouse_up(x - 100., y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    let resized = bounds(&h);
    assert!(resized.width < w.width);
    h.size = original;
    h.frame();
    assert_eq!(bounds(&h), resized);
    assert!(h.is_marked("pref-shortcut"));
}

#[test]
fn spacing_hint_explains_the_active_scale_without_remounting_the_menu() {
    use taskmanager_core::settings::{Motion, Spacing};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    for floating in [false, true] {
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|p| {
            p.motion = Motion::Off;
            p.floating_settings = floating;
        });
        let mut h = Harness::with_state(state);
        h.click("settings-button");
        h.click("jump-graphs");
        h.mark("pref-spacing");
        let hint = |h: &Harness| h.label_text("spacing-hint");
        let recent = hint(&h);
        assert!(recent.contains("right"));
        h.click("pref-compress");
        assert!(hint(&h).contains("equal"));
        assert_eq!(h.state.settings().spacing, Spacing::Fit);
        h.click("pref-compress");
        assert_eq!(hint(&h), recent);
        h.state.edit_settings(|p| p.spacing = Spacing::Uniform);
        h.frame();
        assert!(hint(&h).contains("evenly"));
        h.state.edit_settings(|p| p.spacing = Spacing::Px8);
        h.frame();
        assert!(hint(&h).contains("fit"));
        assert!(h.is_marked("pref-spacing"));
        h.state.edit_settings(|p| {
            p.language = taskmanager_core::language::Language::Spanish;
            p.spacing = Spacing::Fit;
        });
        h.frame();
        assert!(hint(&h).contains("derecha"));
        h.click("pref-compress");
        assert!(hint(&h).contains("mismo ancho"));
        let label = control::<agg_gui::Label>(&h, "spacing-hint");
        assert_eq!(label.shown_text(), label.text_str());
    }
}
