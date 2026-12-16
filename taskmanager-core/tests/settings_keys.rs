//! Exercise Settings through the same keyboard dispatch as the shell.
mod common;
use agg_gui::{clock, platform::override_platform_for_thread, ui_thread, Key, Modifiers, Platform};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{settings::Motion, AppState, Page};

fn desktop(floating: bool, motion: Motion) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.enable_desktop(None);
    s.start_demo();
    s.set_page(Page::Performance);
    s.edit_settings(|p| {
        p.motion = motion;
        p.floating_settings = floating;
    });
    Harness::with_state(s)
}

fn press(h: &mut Harness, key: Key) {
    h.app.on_key_down(key, Modifiers::default());
    h.frame();
}

#[test]
fn desktop_shortcuts_use_the_host_modifier_and_return_to_the_previous_page() {
    let _time = clock::scoped_virtual(None);
    for os in [Platform::MacOS, Platform::Windows, Platform::Linux] {
        let _os = override_platform_for_thread(os);
        let cmd = Modifiers {
            meta: os == Platform::MacOS,
            ctrl: os != Platform::MacOS,
            ..Default::default()
        };
        for floating in [false, true] {
            let mut h = desktop(floating, Motion::Off);
            for other in [
                Modifiers::default(),
                Modifiers {
                    ctrl: cmd.meta,
                    meta: cmd.ctrl,
                    ..Default::default()
                },
                Modifiers { alt: true, ..cmd },
                Modifiers { shift: true, ..cmd },
                Modifiers {
                    ctrl: true,
                    meta: true,
                    ..cmd
                },
            ] {
                h.app.on_key_down(Key::Char(','), other);
                h.frame();
                assert!(!h.visible("pref-theme"));
            }
            h.app.on_key_down(Key::Char('b'), cmd);
            h.frame();
            assert!(!h.state.sidebar_visible());
            for _ in 0..2 {
                h.app.on_key_down(Key::Char(','), cmd);
                h.frame();
                assert!(h.visible("pref-theme"));
                assert_eq!(
                    h.state.page(),
                    if floating {
                        Page::Performance
                    } else {
                        Page::Settings
                    }
                );
            }
            h.click("pref-theme");
            press(&mut h, Key::Escape);
            assert!(h.visible("pref-theme"));
            assert_eq!(h.property("pref-theme", "open"), "false");
            press(&mut h, Key::Escape);
            assert!(!h.visible("pref-theme"));
            assert_eq!(h.state.page(), Page::Performance);
        }
    }
}

#[test]
fn section_keys_reverse_the_active_slide_and_respect_open_menus() {
    let _time = clock::scoped_virtual(None);
    for floating in [false, true] {
        let mut h = desktop(floating, Motion::Fps60);
        h.state.show_settings();
        h.frame();
        clock::advance(Duration::from_millis(400));
        h.frame();
        let top = h.rect("pref-smooth").y;
        h.click("pref-theme");
        press(&mut h, Key::PageDown);
        clock::advance(Duration::from_millis(400));
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, top);
        press(&mut h, Key::Escape);
        press(&mut h, Key::PageDown);
        clock::advance(Duration::from_millis(100));
        h.frame();
        let mid = h.rect("pref-smooth").y;
        assert!(mid > top);
        press(&mut h, Key::PageUp);
        assert_eq!(h.rect("pref-smooth").y, mid);
        clock::advance(Duration::from_millis(400));
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, top);
        h.state.edit_settings(|p| p.motion = Motion::Off);
        h.frame();
        press(&mut h, Key::End);
        let bottom = h.rect("pref-smooth").y;
        assert!(bottom > mid);
        press(&mut h, Key::Home);
        assert_eq!(h.rect("pref-smooth").y, top);
        h.app.on_key_down(Key::PageDown, Modifiers::default());
        press(&mut h, Key::PageDown);
        let second = h.rect("pref-smooth").y;
        h.click("jump-processes");
        assert_eq!(h.rect("pref-smooth").y, second);
    }
}

#[test]
fn find_selects_the_filter_across_all_searchable_pages() {
    let _time = clock::scoped_virtual(None);
    let _os = override_platform_for_thread(Platform::MacOS);
    let mut h = desktop(true, Motion::Off);
    let cmd = Modifiers {
        meta: true,
        ..Default::default()
    };
    for page in [
        Page::Processes,
        Page::Users,
        Page::Services,
        Page::StartupApps,
        Page::InstalledApps,
        Page::Drivers,
        Page::Connections,
        Page::DiskSpace,
    ] {
        h.state.set_page(page);
        h.frame();
        let id = if matches!(page, Page::Processes | Page::Users) {
            "process-search"
        } else {
            "inventory-search"
        };
        for query in ["no match xyz", "a"] {
            h.app.on_key_down(Key::Char('f'), cmd);
            h.frame();
            assert!(h.app.focused_is_text_input(), "{page:?}");
            h.app.on_text_input(query);
            h.frame();
            let field = agg_gui::widget::find_widget_by_id(h.app.root(), id)
                .unwrap()
                .as_any()
                .unwrap()
                .downcast_ref::<agg_gui::TextField>()
                .unwrap();
            assert_eq!(field.text(), query, "{page:?}");
        }
        h.app.on_key_down(Key::Char(','), cmd);
        h.frame();
        assert!(h.visible("pref-theme"));
        h.app.on_key_down(Key::Char('f'), cmd);
        h.frame();
        assert!(!h.app.focused_is_text_input());
        press(&mut h, Key::Escape);
        assert_eq!(h.state.page(), page);
    }
}

#[test]
fn modal_sheet_owns_keyboard_until_dismissed() {
    use std::{cell::Cell, rc::Rc};
    let _time = clock::scoped_virtual(None);
    let _os = override_platform_for_thread(Platform::Windows);
    let mut h = desktop(false, Motion::Off);
    let visible = Rc::new(Cell::new(true));
    let sheet = agg_gui::ModalSheet::new(visible.clone(), Box::new(agg_gui::SizedBox::new()));
    let fonts = taskmanager_core::install_theme_and_fonts(1.).unwrap();
    h.app = taskmanager_core::build_app_with(&h.state, &fonts, vec![Box::new(sheet)]);
    h.frame();
    let ctrl = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    h.app.on_key_down(Key::Char(','), ctrl);
    h.app.on_key_down(Key::Char('b'), ctrl);
    h.frame();
    assert!(h.state.sidebar_visible());
    assert_eq!(h.state.page(), Page::Performance);
    press(&mut h, Key::Escape);
    assert!(!visible.get());
    h.app.on_key_down(Key::Char(','), ctrl);
    h.frame();
    assert_eq!(h.state.page(), Page::Settings);
}

#[test]
fn browser_keeps_its_shortcuts_and_desktop_hints_follow_the_platform() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let _os = override_platform_for_thread(Platform::Linux);
    let s = AppState::new();
    s.start_demo();
    s.set_page(Page::Processes);
    let mut web = Harness::with_state(s);
    for key in ['f', 'b', ','] {
        web.app.on_key_down(
            Key::Char(key),
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        );
        web.frame();
        assert!(!web.app.has_focus());
        assert!(web.state.sidebar_visible());
        assert_eq!(web.state.page(), Page::Processes);
    }
    let mut h = desktop(false, Motion::Off);
    h.state.set_page(Page::Processes);
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert_eq!(
        h.tooltip("settings-button").as_deref(),
        Some("Ajustes  ·  Ctrl+,")
    );
    assert!(h.tooltip("process-search").unwrap().ends_with("Ctrl+F"));
    assert!(h.tooltip("sidebar-toggle").unwrap().ends_with("Ctrl+B"));
}

#[test]
fn queued_sections_survive_rebuilds_in_the_page_and_dialog() {
    let _time = clock::scoped_virtual(None);
    for floating in [false, true] {
        let mut h = desktop(floating, Motion::Fps60);
        h.state.show_settings();
        h.frame();
        clock::advance(Duration::from_millis(400));
        h.frame();
        let top = h.rect("pref-smooth").y;
        h.app.on_key_down(Key::PageDown, Modifiers::default());
        h.app.on_key_down(Key::PageDown, Modifiers::default());
        h.state
            .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
        clock::advance(Duration::from_millis(450));
        h.frame();
        let second = h.rect("pref-smooth").y;
        assert!(second > top, "lost keyboard jump, floating {floating}");
        h.click("jump-processes");
        clock::advance(Duration::from_millis(450));
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, second);
        h.click_before_frame("jump-appearance");
        h.state.toggle_theme();
        clock::advance(Duration::from_millis(450));
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, top);
    }
}

#[test]
fn repeated_section_input_before_layout_keeps_the_first_deadline() {
    let _time = clock::scoped_virtual(None);
    for motion in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        let mut h = desktop(false, motion);
        h.state.show_settings();
        h.frame();
        let top = h.rect("pref-smooth").y;
        h.click_before_frame("jump-about");
        clock::advance(Duration::from_millis(100));
        h.app.on_key_down(Key::End, Modifiers::default());
        h.frame();
        let mid = h.rect("pref-smooth").y;
        assert!(mid > top);
        clock::advance(Duration::from_millis(300));
        h.frame();
        let bottom = h.rect("pref-smooth").y;
        assert!(bottom > mid);
        press(&mut h, Key::Home);
        clock::advance(Duration::from_millis(400));
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, top);
        press(&mut h, Key::End);
        clock::advance(Duration::from_millis(100));
        h.frame();
        assert_eq!(h.rect("pref-smooth").y, mid);
    }
}

#[test]
fn a_wheel_event_after_a_queued_jump_keeps_control_of_the_scroll() {
    let _time = clock::scoped_virtual(None);
    let mut h = desktop(false, Motion::Fps60);
    h.state.show_settings();
    h.frame();
    clock::advance(Duration::from_millis(500));
    h.frame();
    let top = h.rect("pref-smooth").y;
    h.app.on_key_down(Key::End, Modifiers::default());
    h.app.on_mouse_wheel(580., 440., -2.);
    h.frame();
    let wheel = h.rect("pref-smooth").y;
    assert!(wheel > top);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_eq!(h.rect("pref-smooth").y, wheel);
    // With the order reversed, the keyboard should take precedence.
    h.app.on_mouse_wheel(580., 440., -2.);
    press(&mut h, Key::End);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert!(h.rect("pref-smooth").y > wheel);
}

#[test]
fn section_names_fit_compact_settings_and_give_long_translations_room() {
    use taskmanager_core::language::Language;
    let _time = clock::scoped_virtual(None);
    for language in [Language::English, Language::Spanish] {
        let mut h = desktop(false, Motion::Fps60);
        h.state.enable_updates(|| Err("Offline".into()), |_| Ok(()));
        h.state.edit_settings(|p| p.language = language);
        h.state.show_settings();
        for width in [800., 940., 1100.] {
            h.size = agg_gui::Size::new(width, 600.);
            h.frame();
            let mut end = 0.;
            for section in [
                "appearance",
                "graphs",
                "processes",
                "desktop",
                "window",
                "updates",
                "about",
            ] {
                let id = format!("jump-{section}");
                let rect = h.rect(&id);
                assert!(rect.x >= end && rect.x + rect.width <= width);
                end = rect.x + rect.width;
                let name = h.tooltip(&id).unwrap();
                assert_eq!(h.property(&id, "label"), name, "{language:?} at {width}");
                let button = agg_gui::widget::find_widget_by_id(h.app.root(), &id).unwrap();
                let label = button.children()[0].bounds();
                assert!(
                    label.x >= 4. && label.x + label.width <= rect.width - 4.,
                    "{name} at {width}: {label:?} inside {rect:?}"
                );
            }
        }
    }
}

#[test]
fn compact_underline_tracks_both_edges_and_reverses_without_a_jump() {
    let _time = clock::scoped_virtual(None);
    let mut h = desktop(false, Motion::Fps60);
    h.state.enable_updates(|| Err("Offline".into()), |_| Ok(()));
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.state.show_settings();
    h.size = agg_gui::Size::new(800., 600.);
    h.frame();
    let start = h.rect("jump-graphs");
    let end = h.rect("jump-updates");
    assert!(end.width > start.width + 20.);
    let underline = |h: &mut Harness, save: bool| {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let rgba = fb.pixels_flipped();
        if save {
            if let Some(path) = std::env::var_os("TM_TAB_PREVIEW") {
                std::fs::write(
                    path,
                    agg_gui::screenshot::encode_png_rgba(&rgba, 800, 600).unwrap(),
                )
                .unwrap();
            }
        }
        let row = (600. - start.y + 6.) as usize;
        let mut xs = (254..786).filter(|x| {
            let i = (row * 800 + x) * 4;
            i16::from(rgba[i + 2]) - i16::from(rgba[i]) > 60
        });
        (
            xs.next().unwrap() as f64,
            xs.next_back().unwrap() as f64 + 1.,
        )
    };
    let settle = |h: &mut Harness| {
        h.app.on_mouse_move(0., 0.);
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    h.click("jump-graphs");
    settle(&mut h);
    let first = underline(&mut h, false);
    let aligned = |(left, right): (f64, f64), tab: agg_gui::Rect| {
        assert!(
            (left - tab.x - 6.).abs() <= 1. && (right - tab.x - tab.width + 6.).abs() <= 1.,
            "{left}..{right} at {tab:?}"
        );
    };
    aligned(first, start);
    h.click("jump-updates");
    clock::advance(Duration::from_millis(100));
    h.frame();
    let mid = underline(&mut h, false);
    h.click("jump-graphs");
    assert_eq!(mid, underline(&mut h, false));
    settle(&mut h);
    assert_eq!(first, underline(&mut h, false));
    h.click("jump-updates");
    settle(&mut h);
    let last = underline(&mut h, true);
    aligned(last, end);
    // Retarget with motion disabled. No intermediate highlight should remain.
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    h.click("jump-graphs");
    assert_eq!(first, underline(&mut h, false));
    let fraction = (mid.0 - first.0) / (last.0 - first.0);
    assert!(fraction > 0. && fraction < 1.);
    assert!((mid.1 - first.1 - fraction * (last.1 - first.1)).abs() <= 2.);
}
