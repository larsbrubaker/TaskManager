//! Check the two selection backgrounds through the production paint path.
mod common;
use agg_gui::{clock, ui_thread, Framebuffer, GfxCtx};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    settings::Motion,
    ui::chrome::{nav_row_id, SETTINGS_BUTTON_ID},
    AppState, Page,
};

fn sidebar(mode: Motion, floating: bool) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.edit_settings(|p| {
        p.motion = mode;
        p.floating_settings = floating;
    });
    Harness::with_state(state)
}

fn colors(h: &mut Harness, elapsed: u64) -> [u8; 2] {
    clock::advance(Duration::from_millis(elapsed));
    h.app.layout(h.size);
    let mut fb = Framebuffer::new(h.size.width as u32, h.size.height as u32);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    let pixels = fb.pixels_flipped();
    [
        nav_row_id(Page::Summary.id()),
        SETTINGS_BUTTON_ID.to_owned(),
    ]
    .map(|id| {
        let r = h.rect(&id);
        let x = (r.x + r.width - 7.) as usize;
        let y = (h.size.height - r.y - r.height * 0.5) as usize;
        let offset = 4 * (y * h.size.width as usize + x);
        pixels[offset + 2].saturating_sub(pixels[offset])
    })
}

#[test]
fn settings_crossfade_reverses_without_a_flash() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    let start = colors(&mut h, 0);
    h.state.open_settings();
    assert_eq!(colors(&mut h, 0), start);
    let mid = colors(&mut h, 100);
    assert!(mid[0] < start[0] && mid[1] > start[1], "{start:?} {mid:?}");
    h.state.set_page(Page::Summary);
    assert_eq!(colors(&mut h, 0), mid);
    assert_eq!(colors(&mut h, 210), start);
    h.state.open_settings();
    colors(&mut h, 0);
    let end = colors(&mut h, 210);
    assert!(end[0] < mid[0] && end[1] > mid[1], "{mid:?} {end:?}");
    h.state.set_page(Page::Summary);
    assert_eq!(colors(&mut h, 0), end);
    h.state.edit_settings(|p| p.motion = Motion::Off);
    assert_eq!(colors(&mut h, 0), start);
}

#[test]
fn floating_settings_keeps_the_page_selected() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps30, true);
    let start = colors(&mut h, 0);
    h.state.open_settings();
    assert_eq!(colors(&mut h, 0), start);
    let mid = colors(&mut h, 100);
    let end = colors(&mut h, 110);
    assert_eq!([mid[0], end[0]], [start[0]; 2]);
    assert!(start[1] < mid[1] && mid[1] < end[1]);
    h.state.open_settings();
    assert_eq!(colors(&mut h, 0), end);
    assert_eq!(colors(&mut h, 210), start);
}

#[test]
fn settings_button_keeps_its_footer_insets() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    for page in [Page::Summary, Page::Settings] {
        h.state.set_page(page);
        h.frame();
        let r = h.rect(SETTINGS_BUTTON_ID);
        assert_eq!((r.x, r.y, r.width, r.height), (4., 4., 109., 28.));
    }
}

fn settings_tabs(h: &mut Harness, elapsed: u64) -> Vec<u8> {
    clock::advance(Duration::from_millis(elapsed));
    h.app.layout(h.size);
    let mut fb = Framebuffer::new(h.size.width as u32, h.size.height as u32);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    let data = fb.pixels_flipped();
    let w = h.size.width as usize;
    (58..96)
        .flat_map(|y| &data[(w * y + 300) * 4..(w * y + 1040) * 4])
        .copied()
        .collect::<Vec<_>>()
}

// Compare the same fixed region of Settings over time. Input must be
// live on the first frame, before the entrance finishes.
#[test]
fn page_content_eases_in_at_the_selected_rate_without_moving_controls() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps30, false);
    h.state.open_settings();
    let first = settings_tabs(&mut h, 0);
    let target = h.rect("jump-graphs");
    assert_eq!(settings_tabs(&mut h, 20), first);
    let mid = settings_tabs(&mut h, 60);
    let end = settings_tabs(&mut h, 140);
    let distance = |frame: &[u8]| {
        frame
            .iter()
            .zip(&end)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum::<u64>()
    };
    assert!(distance(&first) > distance(&mid) && distance(&mid) > 0);
    assert_eq!(target, h.rect("jump-graphs"));
    assert_eq!(settings_tabs(&mut h, 400), end);
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.open_settings();
    assert_eq!(settings_tabs(&mut h, 0), end);
}

#[test]
fn hidden_sidebar_navigation_finishes_on_the_original_deadline() {
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.set_sidebar_visible(false);
        state.edit_settings(|s| s.motion = mode);
        let mut h = Harness::with_state(state);
        clock::advance(Duration::from_secs(1));
        h.frame();
        let start = clock::now();
        h.state.set_page(Page::Benchmarks);
        h.frame();
        let expected = (0.21 * f64::from(mode.fps())).ceil() as usize;
        for step in 1..=expected {
            assert!(!h.app.wants_draw(), "{mode:?} polling at step {step}");
            let deadline = h.app.next_draw_deadline().expect("pending reveal");
            assert!(deadline > clock::now());
            clock::advance(deadline - clock::now());
            if step == 3 {
                h.state.set_page(Page::Recorder);
            }
            h.frame();
        }
        assert_eq!(
            clock::since(start),
            Duration::from_millis(if mode == Motion::Off { 0 } else { 210 })
        );
        assert!(!h.app.wants_draw());
        assert!(
            h.app.next_draw_deadline().is_none(),
            "{mode:?} kept a deadline after settling"
        );
    }
}

// Measure the painted pill between the first and last row centers. Ignore the
// one-pixel divider by looking for a continuous band of the selection tint.
fn travel(h: &mut Harness, height: f64, ms: u64) -> f64 {
    clock::advance(Duration::from_millis(ms));
    h.size.height = height;
    h.app.layout(h.size);
    let mut fb = Framebuffer::new(h.size.width as u32, height as u32);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    let top = h.rect(&nav_row_id(Page::Summary.id()));
    let bottom = h.rect(&nav_row_id(Page::Benchmarks.id()));
    let x = (top.x + top.width - 10.) as usize;
    let mut run = 0;
    let mut longest = (0, 0);
    for y in bottom.y.floor() as usize..(top.y + top.height).ceil() as usize {
        let offset = (y * h.size.width as usize + x) * 4;
        if fb.pixels()[offset + 2].saturating_sub(fb.pixels()[offset]) > 20 {
            run += 1;
            if run > longest.0 {
                longest = (run, y + 1);
            }
        } else {
            run = 0;
        }
    }
    assert!((longest.0 as f64 - top.height).abs() <= 2., "{longest:?}");
    let center = longest.1 as f64 - longest.0 as f64 / 2.;
    (top.y + top.height / 2. - center) / (top.y - bottom.y)
}

#[test]
fn resizing_during_navigation_preserves_progress_and_deadline() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    assert!(travel(&mut h, 800., 0).abs() < 0.003);
    h.state.set_page(Page::Benchmarks);
    travel(&mut h, 800., 0);
    let mid = travel(&mut h, 800., 55);
    assert!(mid > 0. && mid < 1.);
    let compact = travel(&mut h, 600., 0);
    assert!((compact - mid).abs() < 0.003, "{mid} became {compact}");
    let later = travel(&mut h, 670., 20);
    assert!(later > mid && later < 1.);
    h.state.set_page(Page::Summary);
    assert!((travel(&mut h, 800., 0) - later).abs() < 0.003);
    let returning = travel(&mut h, 600., 65);
    assert!(returning > 0. && returning < later);
    assert!(travel(&mut h, 800., 145).abs() < 0.003);
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn appearance_rebuilds_keep_navigation_and_settings_fades_in_flight() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps120, false);
    h.state.set_page(Page::Benchmarks);
    travel(&mut h, 800., 0);
    let mid = travel(&mut h, 800., 65);
    assert!(mid > 0. && mid < 1.);
    h.state.toggle_theme();
    let dark = travel(&mut h, 800., 0);
    assert!((dark - mid).abs() < 0.003, "{mid} became {dark}");
    h.state.set_page(Page::Summary);
    colors(&mut h, 0);
    let initial = colors(&mut h, 220);
    h.state.open_settings();
    colors(&mut h, 0);
    let fading = colors(&mut h, 80);
    h.state
        .edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    assert_eq!(colors(&mut h, 0), fading);
    let settled = colors(&mut h, 150);
    for i in 0..2 {
        assert_ne!(initial[i], fading[i]);
        assert_ne!(fading[i], settled[i]);
    }
}

#[test]
fn page_fade_keeps_its_exact_frame_across_appearance_changes() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    h.state.open_settings();
    settings_tabs(&mut h, 0);
    let mid = settings_tabs(&mut h, 55);
    h.state.toggle_theme();
    let dark = settings_tabs(&mut h, 0);
    assert!(dark != mid);
    h.state.toggle_theme();
    assert!(
        settings_tabs(&mut h, 0) == mid,
        "theme change interrupted the fade"
    );
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
    let localized = settings_tabs(&mut h, 0);
    assert!(localized != mid);
    h.state
        .edit_settings(|p| p.language = taskmanager_core::language::Language::English);
    assert!(
        settings_tabs(&mut h, 0) == mid,
        "language change interrupted the fade"
    );
    assert!(settings_tabs(&mut h, 155) != mid);
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn late_first_paint_keeps_navigation_on_the_page_clock() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    travel(&mut h, 700., 0);
    h.state.set_page(Page::Benchmarks);
    let mid = travel(&mut h, 700., 100);
    assert!(mid > 0. && mid < 1., "highlight at {mid}");
    assert!((travel(&mut h, 700., 110) - 1.).abs() < 0.003);
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn late_first_paint_keeps_inline_settings_in_sync() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps30, false);
    let initial = colors(&mut h, 0);
    h.state.open_settings();
    let mid = colors(&mut h, 100);
    assert!(mid[0] < initial[0] && mid[1] > initial[1]);
    let end = colors(&mut h, 110);
    assert!(end[0] < mid[0] && end[1] > mid[1]);
    assert!(h.app.next_draw_deadline().is_none());
    h.state.set_page(Page::Summary);
    assert_eq!(colors(&mut h, 250), initial);
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn navigation_after_a_paint_pause_gets_a_fresh_reveal() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    h.state.set_sidebar_visible(false);
    h.frame();
    clock::advance(Duration::from_secs(1));
    h.frame();
    h.state.set_page(Page::Benchmarks);
    h.frame();
    clock::advance(Duration::from_secs(1));
    h.state.open_settings();
    let first = settings_tabs(&mut h, 0);
    let end = settings_tabs(&mut h, 210);
    assert!(first != end, "a previous fade consumed the new page change");
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn interacting_with_rebuilt_settings_restores_full_contrast_immediately() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    h.state.open_settings();
    settings_tabs(&mut h, 0);
    h.state.toggle_theme();
    let fading = settings_tabs(&mut h, 35);
    h.click("jump-appearance");
    h.app.on_mouse_move(0., 0.);
    let active = settings_tabs(&mut h, 0);
    assert!(active != fading);
    assert!(active == settings_tabs(&mut h, 220));
    h.state.set_page(Page::Summary);
    h.frame();
    clock::advance(Duration::from_millis(250));
    h.frame();
    h.state.open_settings();
    assert!(settings_tabs(&mut h, 0) != active);
    h.state.edit_settings(|s| s.motion = Motion::Off);
    assert!(settings_tabs(&mut h, 0) == active);
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn navigation_wakes_on_its_new_cadence_and_sleeps_when_cancelled() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps120, false);
    h.state.open_settings();
    h.frame();
    let start = clock::now();
    clock::advance(Duration::from_millis(4));
    h.state.edit_settings(|s| s.motion = Motion::Fps30);
    h.frame();
    let next = clock::now() + Duration::from_secs_f64(1. / 30.);
    assert_eq!(h.app.next_draw_deadline(), Some(next));
    clock::advance(start + Duration::from_millis(10) - clock::now());
    assert!(!h.app.wants_draw());
    clock::advance(next - clock::now());
    assert!(h.app.wants_draw());
    h.frame();
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn closing_sidebar_cancels_its_outdated_frame_when_motion_stops() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, false);
    h.state.set_sidebar_visible(false);
    h.frame();
    let next = h.app.next_draw_deadline().unwrap();
    clock::advance(next - clock::now());
    assert!(h.app.wants_draw());
    h.frame();
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert!(!h.visible(taskmanager_core::ui::chrome::SIDEBAR_ID));
    assert!(h.app.next_draw_deadline().is_none());
}

#[test]
fn floating_settings_catches_up_after_missed_frames() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps60, true);
    let start = colors(&mut h, 0);
    h.state.open_settings();
    let end = colors(&mut h, 250);
    assert!(end[1] > start[1]);
    assert_eq!(end, colors(&mut h, 250));
    h.state.open_settings();
    assert_eq!(start, colors(&mut h, 250));
}
