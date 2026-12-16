//! Exercise disk exploration through the same controls used by the desktop shell.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{settings::Motion, AppState, Page};

fn open() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.start_demo();
    s.set_page(Page::DiskSpace);
    let mut h = Harness::with_state(s);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}
fn advance(h: &mut Harness, ms: u64) {
    clock::advance(Duration::from_millis(ms));
    h.frame();
}
fn next(h: &mut Harness, id: &str) {
    h.click(id);
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
}

#[test]
fn selecting_mid_transition_does_not_snap_to_the_destination() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    next(&mut h, "disk-view");
    advance(&mut h, 20);
    let moving = h.rect("file-tile-0");
    h.click("file-tile-0");
    assert!(h.label_text("disk-path").contains("Studio 01.mov"));
    assert_eq!(moving, h.rect("file-tile-0"));
    advance(&mut h, 400);
    assert_ne!(moving, h.rect("file-tile-0"));
}

#[test]
fn sidebar_filters_tracked_files_and_search_without_changing_scan_totals() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    let total = h.label_text("disk-total");
    h.click("disk-folder-1");
    assert!(h.label_text("disk-path").contains("Projects"));
    assert_eq!(h.label_text("inventory-count"), "33 of 100 shown");
    assert!(!h.visible("file-tile-0"));
    h.click("inventory-search");
    h.app.on_text_input("Release");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "11 of 100 shown");
    h.click("disk-type-0");
    assert_eq!(h.label_text("inventory-count"), "0 of 100 shown");
    assert_eq!(h.label_text("disk-total"), total);
    h.click("disk-clear-scope");
    assert_eq!(h.label_text("inventory-count"), "11 of 100 shown");
}

#[test]
fn filtering_eases_the_surviving_tiles_and_respects_motion_off() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps60, Motion::Off] {
        let mut h = open();
        h.state.edit_settings(|s| s.motion = mode);
        h.frame();
        let start = h.rect("file-tile-0");
        h.click("disk-type-0");
        advance(&mut h, 75);
        let mid = h.rect("file-tile-0");
        advance(&mut h, 400);
        let end = h.rect("file-tile-0");
        assert_ne!(start, end);
        assert_ne!(start, mid);
        assert_eq!(mid == end, mode == Motion::Off);
        h.click("Scan Downloads");
        assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
        assert!(!h.visible("disk-clear-scope"));
    }
}

#[test]
fn inspect_group_then_return_to_all_files() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    next(&mut h, "disk-group");
    h.click("file-tile-0");
    h.click("disk-inspect");
    assert_eq!(h.label_text("inventory-count"), "34 of 100 shown");
    assert!(h.visible("file-tile-0"));
    assert!(!h.visible("file-tile-1"));
    h.click("disk-clear-scope");
    assert_eq!(h.label_text("inventory-count"), "100 of 100 shown");
    next(&mut h, "disk-group");
    assert_eq!(h.label_text("inventory-count"), "6 groups");
}

#[test]
fn largest_visible_label_stays_clickable_when_smaller_tiles_cross_it() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    next(&mut h, "disk-view");
    advance(&mut h, 90);
    h.click("file-tile-0");
    assert!(
        h.label_text("disk-path").contains("Studio 01.mov"),
        "{}",
        h.label_text("disk-path")
    );
}

#[test]
fn first_history_entry_and_scan_buttons_fit_at_minimum_size() {
    let _time = clock::scoped_virtual(None);
    let h = open();
    for id in [
        "disk-volume",
        "disk-start",
        "disk-history-0",
        "disk-type-0",
        "disk-folder-4",
    ] {
        let r = h.rect(id);
        assert!(r.y >= 43. && r.y + r.height <= 646., "{id}: {r:?}");
    }
}

#[test]
fn group_search_does_not_hide_files_inside_the_selected_group() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    next(&mut h, "disk-group");
    h.click("inventory-search");
    h.app.on_text_input("Archives");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 group");
    h.click("file-tile-3");
    h.click("disk-inspect");
    assert_eq!(h.label_text("inventory-count"), "11 of 100 shown");
}

#[test]
fn scan_button_paints_its_whole_height() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.state.set_theme(taskmanager_core::ThemeChoice::Dark);
    h.frame();
    let r = h.rect("disk-start");
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
    let image = fb.pixels_flipped();
    let top = (700. - r.y - r.height) as usize;
    let x = (r.x + 0.5 * r.width) as usize;
    let blue = |y: usize| image[(y * 1100 + x) * 4 + 2] > 140;
    assert!(
        blue(top + 2) && blue(top + r.height as usize - 3),
        "{r:?}, painted rows {:?}",
        (54..108).filter(|y| blue(*y)).collect::<Vec<_>>()
    );
}

#[test]
fn reopening_scan_restores_its_volume_capacity_and_start_target() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    next(&mut h, "disk-volume");
    h.click("disk-start");
    assert!(h.label_text("disk-path").contains("/Volumes/Archive"));
    h.state.set_page(Page::Settings);
    h.frame();
    h.state.set_page(Page::DiskSpace);
    h.frame();
    assert_eq!(h.label_text("volume-title"), "Archive");
    h.click("disk-start");
    assert!(h.label_text("disk-path").contains("/Volumes/Archive"));
}

#[test]
fn recorded_scope_does_not_read_the_live_disk_or_change_the_volume() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("status-record");
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.set_page(Page::DiskSpace);
    h.frame();
    next(&mut h, "disk-volume");
    h.click("disk-start");
    advance(&mut h, 1000);
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(!h.visible("disk-start"));
    assert!(h.label_text("disk-path").contains("/Volumes/Archive"));
    assert_eq!(h.label_text("volume-title"), "Archive");
    h.click("disk-type-0");
    assert_eq!(h.label_text("inventory-count"), "34 of 100 shown");
    assert_eq!(h.label_text("volume-title"), "Archive");
    h.state.open_settings();
    h.frame();
    h.app.on_key_down(Key::Escape, Modifiers::default());
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "34 of 100 shown");
    assert_eq!(h.label_text("volume-title"), "Archive");
}

#[test]
fn list_drawer_reverses_from_current_height_and_obeys_reduced_motion() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps60, Motion::Off] {
        let mut h = open();
        h.state.edit_settings(|s| s.motion = mode);
        h.frame();
        let height = h.rect("disk-map").height;
        h.click("disk-expand");
        advance(&mut h, 60);
        let mid = h.rect("disk-map").height;
        assert!(mid < height);
        if mode == Motion::Fps60 {
            assert!(mid > height - 188.);
            h.click("disk-expand");
            assert_eq!(h.rect("disk-map").height, mid);
            advance(&mut h, 350);
            assert_eq!(h.rect("disk-map").height, height);
            h.click("disk-expand");
            advance(&mut h, 350);
        }
        assert_eq!(h.rect("disk-map").height, height - 188.);
        h.click("file-tile-0");
        assert!(h.label_text("disk-path").contains("Studio 01.mov"));
    }
}

#[test]
fn compact_bubble_label_has_readable_contrast_after_drawer_settles() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("disk-expand");
    advance(&mut h, 400);
    let r = h.rect("file-tile-1");
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
    let pixels = fb.pixels_flipped();
    let cx = (r.x + r.width / 2.) as usize;
    let cy = (700. - r.y - r.height / 2.) as usize;
    let dark = (cy - 17..cy + 17)
        .map(|y| {
            (cx - 35..cx + 35)
                .filter(|x| pixels[4 * (y * 1100 + x)] < 100)
                .count()
        })
        .sum::<usize>();
    assert!(dark > 50, "only {dark} dark text pixels in {r:?}");
}

#[test]
fn tile_light_reverses_without_jumping_or_resizing() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        let mut h = open();
        h.state.edit_settings(|s| s.motion = mode);
        advance(&mut h, 400);
        for tree in [false, true] {
            if tree {
                next(&mut h, "disk-view");
                advance(&mut h, 400);
            }
            let deadline = |h: &Harness| {
                agg_gui::widget::find_widget_by_id(h.app.root(), "file-tile-0")
                    .unwrap()
                    .next_draw_deadline()
            };
            let r = h.rect("file-tile-0");
            let x = r.x + r.width / 2.;
            let y = 700. - r.y - r.height / 2.;
            // Read the surface halfway between the lettering and the rim.
            let light = |h: &mut Harness| {
                let mut fb = agg_gui::Framebuffer::new(1100, 700);
                h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                let i = 4 * (((y + r.height * 0.28) as usize) * 1100 + x as usize);
                fb.pixels_flipped()[i..i + 3]
                    .iter()
                    .map(|&v| u32::from(v))
                    .sum::<u32>()
            };
            let rest = light(&mut h);
            h.app.on_mouse_move(x, y);
            let first = light(&mut h);
            assert_eq!(
                deadline(&h),
                (mode != Motion::Off)
                    .then(|| clock::now() + Duration::from_secs_f64(1. / f64::from(mode.fps())))
            );
            advance(&mut h, 50);
            let mid = light(&mut h);
            assert!(mid > rest);
            h.app.on_mouse_move(0., 0.);
            if mode == Motion::Off {
                assert_eq!(first, mid);
                assert_eq!(light(&mut h), rest);
            } else {
                assert_eq!(first, rest);
                assert_eq!(light(&mut h), mid);
                advance(&mut h, 50);
                assert!((rest + 1..mid).contains(&light(&mut h)));
            }
            advance(&mut h, 250);
            assert_eq!(light(&mut h), rest);
            assert_eq!(h.rect("file-tile-0"), r);
            assert!(deadline(&h).is_none());
        }
    }
}

#[test]
fn drawer_and_tiles_follow_one_curve_on_short_reversals() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        let mut h = open();
        h.state.edit_settings(|s| s.motion = mode);
        advance(&mut h, 400);
        for tree in [false, true] {
            if tree {
                next(&mut h, "disk-view");
                advance(&mut h, 400);
            }
            let bounds = |h: &Harness| (h.rect("disk-map"), h.rect("file-tile-0"));
            let closed = bounds(&h);
            h.click("disk-expand");
            advance(&mut h, 34);
            let start = bounds(&h);
            let distance = closed.0.height - start.0.height;
            assert!(distance > 0. && distance < 20., "{mode:?}: {distance}");
            h.click("disk-expand");
            assert_eq!(bounds(&h), start);
            advance(&mut h, 50);
            let mid = bounds(&h);
            let progress = (mid.0.height - start.0.height) / distance;
            assert!(progress > 0. && progress < 1.);
            let expected = start.1.y + (closed.1.y - start.1.y) * progress;
            assert!((mid.1.y - expected).abs() < 0.01);
            advance(&mut h, 65);
            assert_eq!(bounds(&h), closed);
        }
    }
}

#[test]
fn settled_drawer_tracks_compact_window_resizes_immediately() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.click("disk-expand");
    advance(&mut h, 400);
    for height in [510., 490., 530., 700.] {
        h.size.height = height;
        h.frame();
        let pose = |h: &Harness| (h.rect("disk-map"), h.rect("file-tile-0"));
        let immediate = pose(&h);
        advance(&mut h, 400);
        assert_eq!(pose(&h), immediate, "height {height}");
    }
}

#[test]
fn scan_controls_stay_aligned_and_search_does_not_move_when_toggling_files() {
    use taskmanager_core::language::Language;
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    for language in [Language::English, Language::Spanish] {
        h.state.edit_settings(|s| s.language = language);
        for width in [1100., 800.] {
            h.size.width = width;
            h.frame();
            let search = h.rect("inventory-search");
            assert!(search.width >= 100., "{language:?} {width} {search:?}");
            let mut left = 240.;
            for id in ["disk-expand", "inventory-search", "disk-group", "disk-view"] {
                let r = h.rect(id);
                let center = |b: agg_gui::Rect| b.y + b.height * 0.5;
                assert!(
                    (center(r) - center(search)).abs() <= 1.,
                    "{id} {r:?} {search:?}"
                );
                assert!(r.x >= left && r.x + r.width <= width - 10., "{id} {r:?}");
                left = r.x + r.width + 4.;
            }
            h.click("disk-expand");
            assert_eq!(h.rect("inventory-search"), search);
            advance(&mut h, 300);
            assert_eq!(h.rect("inventory-search"), search);
        }
    }
}

#[test]
fn expanding_the_viewport_never_shrinks_the_filter_or_loses_focus() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.size.width = 800.;
    h.frame();
    h.click("inventory-search");
    let mut last = h.rect("inventory-search").width;
    for width in (810..=1100).step_by(10) {
        h.size.width = f64::from(width);
        h.frame();
        let field = h.rect("inventory-search").width;
        assert!(
            (last..=last + 10.01).contains(&field),
            "{width}: {last} -> {field}"
        );
        last = field;
    }
    h.app.on_text_input("Release");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "11 of 100 shown");
}

#[test]
fn disk_drawer_keeps_its_clock_across_appearance_and_frame_rate_changes() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.state.edit_settings(|p| {
        p.theme = taskmanager_core::ThemeChoice::Light;
        p.motion = Motion::Fps30;
    });
    h.frame();
    let top = h.rect("disk-map").height;
    h.click("disk-expand");
    advance(&mut h, 100);
    let middle = h.rect("disk-map").height;
    assert!(middle < top && middle > top - 188.);
    h.state.edit_settings(|p| {
        p.theme = taskmanager_core::ThemeChoice::Dark;
        p.motion = Motion::Fps120;
    });
    h.frame();
    assert_eq!(h.rect("disk-map").height, middle);
    advance(&mut h, 9);
    let next = h.rect("disk-map").height;
    assert!(next < middle && next > top - 188.);
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    assert_eq!(h.rect("disk-map").height, next);
    advance(&mut h, 101);
    assert_eq!(h.rect("disk-map").height, top - 188.);
    h.click("disk-expand");
    advance(&mut h, 40);
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    assert_eq!(h.rect("disk-map").height, top);
}

#[test]
fn repeated_scans_keep_the_reviewed_history_row_visible() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    for _ in 0..11 {
        h.click("disk-start");
    }
    advance(&mut h, 450);
    h.app.on_mouse_wheel(990., 412., -2200.);
    advance(&mut h, 500);
    let last = h.rect("disk-history-9");
    assert!(last.y > 35. && last.y < 240., "{last:?}");
    h.click("disk-history-9");
    advance(&mut h, 250);
    assert_eq!(h.rect("disk-history-9"), last);
    h.click("file-tile-0");
    assert_eq!(h.rect("disk-history-9"), last);
}

#[test]
fn history_highlight_reverses_from_its_painted_position_and_retains_completion_time() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    h.size = Size::new(1100., 850.);
    h.frame();
    let first = h.label_text("disk-time-0");
    assert!(
        first.contains("UTC") && first.ends_with("100 files"),
        "{first}"
    );
    h.click("disk-start");
    h.click("disk-start");
    advance(&mut h, 400);
    let marker = |h: &Harness| h.rect("disk-history-marker").y;
    let start = marker(&h);
    h.click("disk-history-2");
    assert_eq!(marker(&h), start);
    advance(&mut h, 75);
    let mid = marker(&h);
    assert!(mid < start && mid > start - 92.);
    h.click("disk-history-0");
    assert_eq!(marker(&h), mid);
    advance(&mut h, 80);
    assert!(marker(&h) > mid);
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert_eq!(marker(&h), start);
    h.click("disk-history-1");
    assert_eq!(marker(&h), start - 46.);
    assert_eq!(h.label_text("disk-time-2"), first);
    if let Some(path) = std::env::var_os("TASKMANAGER_HISTORY_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 850);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 850).unwrap(),
        )
        .unwrap();
    }
    h.click("disk-clear");
    assert!(!h.visible("disk-history-marker"));
}

#[test]
fn switching_between_short_and_long_breakdowns_keeps_history_under_the_pointer() {
    let _time = clock::scoped_virtual(None);
    let mut h = open();
    for _ in 0..5 {
        h.click("Scan Downloads");
        h.click("disk-start");
    }
    advance(&mut h, 400);
    h.app.on_mouse_wheel(990., 412., -2200.);
    advance(&mut h, 500);
    let bottom = h.rect("disk-history-9");
    assert!(bottom.y > 40.);
    h.click("disk-history-9");
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
    assert_eq!(h.rect("disk-history-9"), bottom);
    h.click("disk-history-8");
    assert_eq!(h.label_text("inventory-count"), "100 of 100 shown");
    assert_eq!(h.rect("disk-history-9"), bottom);
}
