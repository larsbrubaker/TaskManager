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

// Compare the same fixed region of Settings over time. Input must be
// live on the first frame, before the entrance finishes.
#[test]
fn page_content_eases_in_at_the_selected_rate_without_moving_controls() {
    let _time = clock::scoped_virtual(None);
    let mut h = sidebar(Motion::Fps30, false);
    let render = |h: &mut Harness, elapsed: u64| {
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
    };
    h.state.open_settings();
    let first = render(&mut h, 0);
    let target = h.rect("jump-graphs");
    assert_eq!(render(&mut h, 20), first);
    let mid = render(&mut h, 60);
    let end = render(&mut h, 140);
    let distance = |frame: &[u8]| {
        frame
            .iter()
            .zip(&end)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum::<u64>()
    };
    assert!(distance(&first) > distance(&mid) && distance(&mid) > 0);
    assert_eq!(target, h.rect("jump-graphs"));
    assert_eq!(render(&mut h, 400), end);
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.open_settings();
    assert_eq!(render(&mut h, 0), end);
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
