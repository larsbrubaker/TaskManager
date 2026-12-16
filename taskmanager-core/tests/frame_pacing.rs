//! Drive the app through the same wake decisions as the reactive desktop shell.
mod common;
use agg_gui::{clock, ui_thread};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{settings::Motion, AppState, Page};

#[test]
fn dashboard_sleeps_between_scheduled_frames() {
    let _time = clock::scoped_virtual(None);
    for (page, mode) in [
        (Page::Summary, Motion::Fps30),
        (Page::Summary, Motion::Fps60),
        (Page::Summary, Motion::Fps120),
        (Page::Summary, Motion::Off),
        (Page::Settings, Motion::Fps30),
        (Page::Performance, Motion::Fps30),
        (Page::Processor, Motion::Fps30),
        (Page::Recorder, Motion::Fps30),
        (Page::PowerFreq, Motion::Fps30),
    ] {
        // Dropping each Harness unbinds the queue. Isolate every run from
        // background wakeups in concurrent dashboard and sidebar tests.
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.motion = mode);
        state.start_demo();
        state.set_page(page);
        let mut h = Harness::with_state(state);
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
        let start = clock::now();
        let mut frames = 0;
        while clock::since(start) < Duration::from_millis(500) {
            assert!(
                !h.app.wants_draw(),
                "{page:?} polling at {:?} in {mode:?}",
                clock::since(start)
            );
            let Some(next) = h.app.next_draw_deadline() else {
                break;
            };
            if next > start + Duration::from_millis(500) {
                break;
            }
            assert!(next > clock::now());
            clock::advance(next - clock::now());
            h.frame();
            frames += 1;
        }

        // The meter and status pulse also request a final frame at 360 ms.
        let expected = if page == Page::PowerFreq {
            (0.36 * f64::from(mode.fps())).ceil() as usize
        } else {
            mode.fps() as usize / 2 + usize::from(mode != Motion::Off)
        };
        assert_eq!(frames, expected, "{page:?} at {mode:?}");
    }
}

#[test]
fn sidebar_yields_until_the_next_navigation_frame() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.edit_settings(|s| s.motion = Motion::Fps30);
    let mut h = Harness::with_state(state);
    clock::advance(Duration::from_secs(1));
    h.frame();
    h.state.set_page(Page::Benchmarks);
    h.frame();
    for i in 1..=7 {
        assert!(!h.app.wants_draw(), "navigation polling before frame {i}");
        let next = h.app.next_draw_deadline().unwrap();
        assert!(next > clock::now());
        clock::advance(next - clock::now());
        h.frame();
    }
    assert!(!h.app.wants_draw());
}

#[test]
fn sidebar_reveals_at_the_selected_rate_without_polling_or_losing_settings() {
    use taskmanager_core::ui::chrome::{page_content_id, SIDEBAR_ID, SIDEBAR_WIDTH};
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        // Dropping each Harness unbinds the queue. Isolate every run from
        // background wakeups in concurrent dashboard and sidebar tests.
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|p| p.motion = mode);
        state.set_page(Page::Settings);
        state.set_sidebar_visible(false);
        let mut h = Harness::with_state(state);
        h.size = agg_gui::Size::new(800., 600.);
        h.frame();
        assert!(!h.visible(SIDEBAR_ID));
        h.mark("pref-motion");
        for shown in [true, false] {
            let start = clock::now();
            h.state.toggle_sidebar();
            h.frame();
            let mut frames = 0;
            let page = page_content_id("settings");
            let mut previous = h.rect(&page).x;
            while clock::since(start) < Duration::from_millis(240) && mode != Motion::Off {
                assert!(
                    !h.app.wants_draw(),
                    "{mode:?} polling at frame {frames}: {}",
                    agg_gui::debug_draw_report(h.app.root())
                );
                let next = h.app.next_draw_deadline().expect("slide wake");
                assert!(next > clock::now() && next <= start + Duration::from_millis(240));
                clock::advance(next - clock::now());
                h.frame();
                let rect = h.rect(&page);
                assert_eq!(rect.x + rect.width, h.size.width);
                assert!(if shown {
                    rect.x >= previous
                } else {
                    rect.x <= previous
                });
                if h.visible(SIDEBAR_ID) {
                    let sidebar = h.rect(SIDEBAR_ID);
                    assert_eq!(sidebar.x + sidebar.width, rect.x);
                }
                let menu = h.rect("pref-motion");
                assert!(menu.x >= rect.x && menu.x + menu.width <= h.size.width);
                assert!(h.is_marked("pref-motion"));
                previous = rect.x;
                frames += 1;
            }
            assert_eq!(frames, (0.24 * f64::from(mode.fps())).ceil() as usize);
            assert_eq!(h.visible(SIDEBAR_ID), shown);
            assert_eq!(previous, if shown { SIDEBAR_WIDTH } else { 0. });
            assert!(!h.app.wants_draw());
        }
    }
}

fn find_panel<'a>(w: &'a dyn agg_gui::Widget, kind: &str) -> Option<&'a dyn agg_gui::Widget> {
    if w.type_name() == kind {
        Some(w)
    } else {
        w.children()
            .iter()
            .find_map(|c| find_panel(c.as_ref(), kind))
    }
}

fn settings_panel(h: &Harness) -> &dyn agg_gui::Widget {
    find_panel(h.app.root(), "SettingsNavigation").unwrap()
}

#[test]
fn settings_reports_section_deadlines_even_when_the_preview_is_idle() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.motion = mode);
        state.set_page(Page::Settings);
        let mut h = Harness::with_state(state);
        clock::advance(Duration::from_secs(1));
        h.frame();
        h.app.on_key_down(agg_gui::Key::End, Default::default());
        h.frame();
        let mut frames = 0;
        while let Some(next) = settings_panel(&h).next_draw_deadline() {
            assert!(!settings_panel(&h).needs_draw());
            assert!(next > clock::now());
            if frames == 0 {
                assert_eq!(
                    next,
                    clock::now() + Duration::from_secs_f64(1. / f64::from(mode.fps()))
                );
            }
            clock::advance(next - clock::now());
            assert!(settings_panel(&h).needs_draw());
            h.frame();
            frames += 1;
            assert!(frames <= 46);
        }
        assert_eq!(frames > 0, mode != Motion::Off, "{mode:?}");
    }
}

#[test]
fn settings_device_fade_wakes_the_panel_without_samples_or_tab_changes() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.motion = mode);
        state.start_demo();
        state.set_page(Page::Settings);
        let mut h = Harness::with_state(state);
        h.frame();
        h.click("jump-graphs");
        clock::advance(Duration::from_secs(1));
        h.frame();
        h.click("preview-network");
        clock::advance(Duration::from_secs(2));
        h.frame();
        let old = h.tooltip("settings-receive").unwrap();
        h.click("preview-device");
        h.app
            .on_key_down(agg_gui::Key::ArrowDown, Default::default());
        h.app.on_key_down(agg_gui::Key::Enter, Default::default());
        h.frame();
        let start = clock::now();
        let mut frames = 0;
        while let Some(next) = settings_panel(&h).next_draw_deadline() {
            assert!(!settings_panel(&h).needs_draw());
            assert!(next > clock::now());
            clock::advance(next - clock::now());
            assert!(settings_panel(&h).needs_draw());
            h.frame();
            frames += 1;
            assert!(frames <= 26);
        }
        assert_eq!(
            frames,
            (0.21 * f64::from(mode.fps())).ceil() as usize,
            "{mode:?}"
        );
        assert_ne!(old, h.tooltip("settings-receive").unwrap());
        assert_eq!(
            clock::since(start),
            Duration::from_millis(if mode == Motion::Off { 0 } else { 210 })
        );
    }
}

#[test]
fn process_properties_ease_in_and_reverse_from_the_visible_height() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.motion = mode);
        state.start_demo();
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        let mut h = Harness::with_state(state);
        h.size = agg_gui::Size::new(1100., 700.);
        h.frame();
        h.click("top-process-0");
        clock::advance(Duration::from_secs(2));
        h.frame();
        let full = h.rect("process-table").height;
        h.click("process-properties");
        if mode == Motion::Off {
            assert_eq!(h.rect("process-table").height, full - 144.);
            continue;
        }
        let step = Duration::from_secs_f64(1. / f64::from(mode.fps()));
        let details = find_panel(h.app.root(), "ProcessDetails").unwrap();
        assert_eq!(details.next_draw_deadline(), Some(clock::now() + step));
        assert!(!details.needs_draw());
        clock::advance(step);
        assert!(details.needs_draw());
        h.frame();
        h.mark("process-path");
        let distance = full - h.rect("process-table").height;
        assert!(
            (1.0..=10.0).contains(&distance),
            "{mode:?} first step {distance}"
        );
        clock::advance(Duration::from_millis(100) - step);
        h.frame();
        assert!(h.is_marked("process-path"));
        let mid = h.rect("process-table").height;
        assert!((60.0..=74.0).contains(&(full - mid)));
        h.click("process-properties");
        assert_eq!(h.rect("process-table").height, mid);
        clock::advance(Duration::from_millis(155));
        h.frame();
        assert_eq!(h.rect("process-table").height, full);
        assert!(!h.visible("property-arch"));
    }
}

#[test]
fn settings_meter_layout_keeps_waking_the_panel_until_the_tracks_settle() {
    use taskmanager_core::settings::MeterIcon;
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.enable_desktop(None);
        state.edit_settings(|s| {
            s.motion = mode;
            s.tray = MeterIcon::Cpu;
        });
        state.set_page(Page::Settings);
        let mut h = Harness::with_state(state);
        h.click("jump-desktop");
        clock::advance(Duration::from_secs(1));
        h.frame();
        assert!(settings_panel(&h).next_draw_deadline().is_none());
        h.state.edit_settings(|s| s.tray = MeterIcon::All);
        h.frame();
        let start = clock::now();
        let mut frames = 0;
        while let Some(next) = settings_panel(&h).next_draw_deadline() {
            assert!(!settings_panel(&h).needs_draw());
            assert!(next > clock::now());
            clock::advance(next - clock::now());
            assert!(settings_panel(&h).needs_draw());
            h.frame();
            frames += 1;
            assert!(frames <= 26);
        }
        assert_eq!(
            frames,
            (0.21 * f64::from(mode.fps())).ceil() as usize,
            "{mode:?}"
        );
        assert_eq!(
            clock::since(start),
            Duration::from_millis(if mode == Motion::Off { 0 } else { 210 })
        );
    }
}

#[test]
fn floating_settings_keeps_the_earliest_of_two_independent_meter_deadlines() {
    use taskmanager_core::settings::MeterIcon;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.enable_desktop(None);
    state.edit_settings(|s| {
        s.motion = Motion::Fps60;
        s.floating_settings = true;
    });
    let mut h = Harness::with_state(state);
    h.click("settings-button");
    clock::advance(Duration::from_secs(1));
    h.frame();
    h.click("jump-desktop");
    clock::advance(Duration::from_secs(1));
    h.frame();
    let window = |h: &Harness| {
        let root = find_panel(h.app.root(), "Window").unwrap();
        root.next_draw_deadline()
    };
    assert_eq!(window(&h), None);
    let start = clock::now();
    h.state.edit_settings(|s| s.live_icon = MeterIcon::Cpu);
    h.frame();
    let interval = Duration::from_secs_f64(1. / 60.);
    assert_eq!(window(&h), Some(start + interval));
    clock::advance(Duration::from_millis(8));
    let later = clock::now();
    h.state.edit_settings(|s| s.tray = MeterIcon::All);
    h.frame();
    assert_eq!(window(&h), Some(start + interval));
    clock::advance(start + interval - clock::now());
    h.frame();
    assert_eq!(window(&h), Some(later + interval));
    clock::advance(start + Duration::from_millis(210) - clock::now());
    h.frame();
    assert_eq!(window(&h), Some(later + Duration::from_millis(210)));
    clock::advance(Duration::from_millis(8));
    h.frame();
    assert_eq!(window(&h), None);
    h.state.edit_settings(|s| s.live_icon = MeterIcon::Off);
    h.frame();
    assert_eq!(window(&h), Some(clock::now() + interval));
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert_eq!(window(&h), None);
}

fn inventory_frames(h: &mut Harness, mode: Motion) {
    // Ask the page directly, without borrowing a timer from the host,
    // telemetry, the sidebar, or a different app window.
    let page = |h: &Harness| {
        find_panel(h.app.root(), "PageReveal")
            .unwrap()
            .next_draw_deadline()
    };
    let start = clock::now();
    let mut frames = 0;
    while let Some(next) = page(h) {
        assert!(
            next > clock::now(),
            "{:?} stale wake {frames}",
            h.state.page()
        );
        assert!(!find_panel(h.app.root(), "PageReveal").unwrap().needs_draw());
        clock::advance(next - clock::now());
        assert!(find_panel(h.app.root(), "PageReveal").unwrap().needs_draw());
        h.frame();
        frames += 1;
        assert!(frames <= 26);
    }
    assert_eq!(
        frames,
        (0.21 * f64::from(mode.fps())).ceil() as usize,
        "{:?} {mode:?}",
        h.state.page()
    );
    assert_eq!(
        clock::since(start),
        Duration::from_millis(if mode == Motion::Off { 0 } else { 210 })
    );
}

#[test]
fn inventory_app_review_drawer_schedules_open_and_close_until_settled() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.motion = mode);
        state.set_page(Page::InstalledApps);
        let mut h = Harness::with_state(state);
        clock::advance(Duration::from_secs(1));
        h.frame();
        h.click("app-review");
        inventory_frames(&mut h, mode);
        assert!(h.visible("app-confirm"));
        h.click("app-cancel");
        inventory_frames(&mut h, mode);
        assert!(h.visible("app-review"));
    }
}

#[test]
fn inventory_selection_schedules_row_and_detail_fades() {
    use agg_gui::{Modifiers, MouseButton, Size};
    let _time = clock::scoped_virtual(None);
    for page in [Page::StartupApps, Page::Services] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.start_demo();
        state.edit_settings(|s| s.motion = Motion::Fps60);
        state.set_page(page);
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        h.frame();
        let r = h.rect("inventory-search");
        for dy in [0., 31.] {
            clock::advance(Duration::from_secs(1));
            h.frame();
            let (x, y) = (r.x + 180., 700. - r.y + 158. + dy);
            h.app.on_mouse_move(x, y);
            h.app
                .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
            h.app
                .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
            h.frame();
        }
        inventory_frames(&mut h, Motion::Fps60);
    }
}

#[test]
fn inventory_merges_mark_and_drawer_wakes_and_forgets_filtered_marks() {
    use agg_gui::{Modifiers, MouseButton, Size};
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = Motion::Fps60);
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    clock::advance(Duration::from_secs(1));
    h.frame();
    let wake = |h: &Harness| {
        find_panel(h.app.root(), "InventoryPanel")
            .unwrap()
            .next_draw_deadline()
    };
    let mark = |h: &mut Harness| {
        h.app.on_mouse_move(280., 178.);
        h.app
            .on_mouse_down(280., 178., MouseButton::Left, Modifiers::default());
        h.app
            .on_mouse_up(280., 178., MouseButton::Left, Modifiers::default());
        h.app.on_mouse_move(0., 0.);
        h.frame();
    };
    let step = Duration::from_secs_f64(1. / 60.);
    let start = clock::now();
    mark(&mut h);
    assert!(h.visible("app-marked"));
    assert_eq!(wake(&h), Some(start + step));
    clock::advance(Duration::from_millis(8));
    let open = clock::now();
    h.click("app-review");
    assert_eq!(wake(&h), Some(start + step));
    clock::advance(start + step - clock::now());
    h.frame();
    assert_eq!(wake(&h), Some(open + step));
    clock::advance(Duration::from_millis(250));
    h.frame();
    assert_eq!(wake(&h), None);
    mark(&mut h);
    assert!(wake(&h).is_some());
    h.click("inventory-search");
    h.app.on_text_input("no matching app");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "0 of 4 shown");
    // The focused text field may still have a caret blink scheduled.
    assert!(wake(&h).is_none_or(|t| t > clock::now() + Duration::from_millis(210)));
}

#[test]
fn inventory_driver_links_stop_after_the_last_drawer_frame() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = Motion::Fps60);
    state.set_page(Page::Drivers);
    let mut h = Harness::with_state(state);
    clock::advance(Duration::from_secs(1));
    h.frame();
    for open in [true, false] {
        h.click("driver-linked-toggle");
        inventory_frames(&mut h, Motion::Fps60);
        assert_eq!(h.visible("driver-link-3"), open);
    }
}

#[test]
fn inventory_switching_motion_off_settles_an_opening_review_in_place() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = Motion::Fps60);
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.mark("inventory-search");
    h.click("app-review");
    clock::advance(Duration::from_millis(45));
    h.frame();
    assert!(!h.visible("app-confirm"));
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert!(h.visible("app-confirm"));
    assert!(h.is_marked("inventory-search"));
    assert!(find_panel(h.app.root(), "InventoryPanel")
        .unwrap()
        .next_draw_deadline()
        .is_none());
    h.click("app-cancel");
    assert!(h.visible("app-review"));
}

#[test]
fn settings_rate_change_keeps_section_direction_and_finish_time() {
    let _time = clock::scoped_virtual(None);
    let run = |change: bool| {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.motion = Motion::Fps120);
        state.set_page(Page::Settings);
        let mut h = Harness::with_state(state);
        clock::advance(Duration::from_secs(1));
        h.frame();
        let start = clock::now();
        h.click("jump-graphs");
        let initial = h.rect("pref-motion").y;
        clock::advance(Duration::from_millis(50));
        h.frame();
        let middle = h.rect("pref-motion").y;
        assert!(middle > initial);
        if change {
            for mode in [Motion::Fps30, Motion::Fps120] {
                let before = h.rect("pref-motion").y;
                h.state.edit_settings(|s| s.motion = mode);
                h.frame();
                assert!(h.rect("pref-motion").y >= before);
                let step = Duration::from_secs_f64(1. / f64::from(mode.fps()));
                assert_eq!(
                    settings_panel(&h).next_draw_deadline(),
                    Some(clock::now() + step)
                );
                clock::advance(step);
                h.frame();
                assert!(h.rect("pref-motion").y > before);
            }
        }
        while let Some(next) = settings_panel(&h).next_draw_deadline() {
            assert!(next > clock::now() && next <= start + Duration::from_millis(380));
            clock::advance(next - clock::now());
            h.frame();
        }
        clock::since(start)
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn inventory_rate_change_keeps_the_opening_drawer_on_schedule() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    state.edit_settings(|s| s.motion = Motion::Fps30);
    state.set_page(Page::InstalledApps);
    let mut h = Harness::with_state(state);
    h.mark("inventory-search");
    let start = clock::now();
    h.click("app-review");
    clock::advance(Duration::from_millis(45));
    h.frame();
    h.state.edit_settings(|s| s.motion = Motion::Fps120);
    h.frame();
    let next = |h: &Harness| {
        find_panel(h.app.root(), "InventoryPanel")
            .unwrap()
            .next_draw_deadline()
    };
    assert_eq!(
        next(&h),
        Some(clock::now() + Duration::from_secs_f64(1. / 120.))
    );
    while let Some(deadline) = next(&h) {
        assert!(deadline > clock::now() && deadline <= start + Duration::from_millis(210));
        clock::advance(deadline - clock::now());
        h.frame();
    }
    assert_eq!(clock::since(start), Duration::from_millis(210));
    assert!(h.visible("app-confirm"));
    assert!(h.is_marked("inventory-search"));
}

#[test]
fn navigation_rate_change_keeps_page_and_sidebar_in_step() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.edit_settings(|s| s.motion = Motion::Fps120);
    let mut h = Harness::with_state(state);
    clock::advance(Duration::from_secs(1));
    h.frame();
    let start = clock::now();
    h.state.set_page(Page::Settings);
    h.state.toggle_sidebar();
    h.frame();
    clock::advance(Duration::from_millis(50));
    h.frame();
    h.state.edit_settings(|s| s.motion = Motion::Fps30);
    h.frame();
    for kind in ["PageReveal", "SidebarViewport"] {
        let panel = find_panel(h.app.root(), kind).unwrap();
        assert_eq!(
            panel.next_draw_deadline(),
            Some(clock::now() + Duration::from_secs_f64(1. / 30.)),
            "{kind}"
        );
    }
    clock::advance(start + Duration::from_millis(210) - clock::now());
    h.frame();
    assert!(find_panel(h.app.root(), "PageReveal")
        .unwrap()
        .next_draw_deadline()
        .is_none());
    // The fifth slow frame falls between the page and sidebar endpoints.
    let fifth = start + Duration::from_millis(50) + Duration::from_secs_f64(5. / 30.);
    assert_eq!(h.app.next_draw_deadline(), Some(fifth));
    clock::advance(fifth - clock::now());
    h.frame();
    assert_eq!(
        h.app.next_draw_deadline(),
        Some(start + Duration::from_millis(240))
    );
}

#[test]
fn process_message_and_system_call_fades_keep_independent_deadlines() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.motion = mode);
        state.start_interactive_demo();
        let mut h = Harness::with_state(state);
        h.click("top-process-0");
        clock::advance(Duration::from_secs(1));
        h.frame();
        h.click("process-properties");
        clock::advance(Duration::from_secs(1));
        h.frame();
        let height = h.rect("process-table").height;
        let start = clock::now();
        h.click("property-write-toggle");
        clock::advance(Duration::from_millis(4));
        h.click("property-unix-toggle");
        let deadline = |h: &Harness| {
            find_panel(h.app.root(), "ProcessDetails")
                .unwrap()
                .next_draw_deadline()
        };
        let mut frames = 0;
        while let Some(next) = deadline(&h) {
            assert!(next > clock::now());
            assert!(next <= start + Duration::from_millis(214));
            clock::advance(next - clock::now());
            h.frame();
            assert_eq!(h.rect("process-table").height, height);
            frames += 1;
        }
        assert_eq!(
            frames,
            2 * (0.21 * f64::from(mode.fps())).ceil() as usize,
            "{mode:?}"
        );
        assert!(h.visible("property-messages-received") && h.visible("property-unix-calls"));
        assert_eq!(
            clock::since(start),
            Duration::from_millis(if mode == Motion::Off { 4 } else { 214 })
        );
    }
}

#[test]
fn live_graphs_keep_moving_through_the_last_quarter_of_each_interval() {
    use taskmanager_core::settings::SampleInterval;
    let _time = clock::scoped_virtual(None);
    for interval in [
        SampleInterval::Half,
        SampleInterval::One,
        SampleInterval::Five,
    ] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| {
            s.motion = Motion::Fps60;
            s.interval = interval;
        });
        state.start_interactive_demo();
        state.set_page(Page::Performance);
        let mut h = Harness::with_state(state);
        clock::advance(interval.duration() * 3 / 4);
        h.frame();
        assert!(
            h.app
                .next_draw_deadline()
                .is_some_and(|t| t > clock::now() && t <= clock::now() + Duration::from_millis(17)),
            "{interval:?}"
        );
        clock::advance(interval.duration() / 4);
        h.frame();
        assert!(h.app.next_draw_deadline().is_none());
    }
}
