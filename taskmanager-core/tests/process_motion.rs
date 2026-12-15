//! Keep a process page's animated controls on their original timeline when
//! appearance and process preferences replace the mounted widgets.
mod common;
use agg_gui::{clock, ui_thread};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{language::Language, settings::Motion, AppState, Page};

fn demo() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.motion = Motion::Fps60);
    Harness::with_state(state)
}

fn advance(h: &mut Harness, ms: u64) {
    clock::advance(Duration::from_millis(ms));
    h.frame();
}

#[test]
fn drawer_keeps_its_height_and_deadline_through_appearance_changes() {
    let _clock = clock::scoped_virtual(None);
    for motion in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        let mut h = demo();
        h.state.edit_settings(|s| s.motion = motion);
        h.click("top-process-0");
        let height = |h: &Harness| h.rect("process-table").height;
        let full = height(&h);
        h.click("process-properties");
        advance(&mut h, 76);
        let first = height(&h);
        assert!(first < full && first > full - 144.);
        h.state.toggle_theme();
        h.frame();
        assert_eq!(height(&h), first);
        advance(&mut h, 56);
        let next = height(&h);
        assert!(next < first && next > full - 144.);
        h.state.edit_settings(|s| s.language = Language::Spanish);
        h.frame();
        assert_eq!(height(&h), next);
        advance(&mut h, 78);
        assert_eq!(height(&h), full - 144.);
        h.click("process-properties");
        advance(&mut h, 85);
        let closing = height(&h);
        assert!(closing > full - 144. && closing < full);
        h.state.edit_settings(|s| s.per_core = !s.per_core);
        h.frame();
        assert_eq!(height(&h), closing);
        h.click("process-properties");
        assert_eq!(height(&h), closing);
        h.state.edit_settings(|s| s.motion = Motion::Off);
        h.frame();
        assert_eq!(height(&h), full - 144.);
    }
}

#[test]
fn property_and_ranking_fades_swap_only_at_the_original_midpoint() {
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.state.set_page(Page::Processes);
    h.frame();
    h.click("rank-context-toggle");
    h.click("rank-switch");
    advance(&mut h, 63);
    h.state.toggle_theme();
    h.frame();
    assert!(h.visible("rank-cpu-0") && h.visible("rank-memory-0"));
    advance(&mut h, 60);
    assert!(h.visible("rank-switches-0") && h.visible("rank-faults-0"));
    h.click("rank-switches-0");
    h.click("process-properties");
    advance(&mut h, 230);
    h.click("property-page-ins-toggle");
    h.click("property-unix-toggle");
    advance(&mut h, 65);
    h.click("property-write-toggle");
    h.state.edit_settings(|s| s.language = Language::Spanish);
    h.frame();
    assert!(h.visible("property-switch-rate") && h.visible("property-user-time"));
    assert!(h.visible("property-written"));
    advance(&mut h, 55);
    assert!(h.visible("property-page-in-rate") && h.visible("property-unix-calls"));
    assert!(h.visible("property-written"));
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert!(h.visible("property-messages-sent"));
    h.state.set_page(Page::Summary);
    h.frame();
    h.click("top-process-0");
    assert!(!h.visible("property-page-in-rate"));
    h.click("process-properties");
    assert!(h.visible("property-switch-rate") && h.visible("property-user-time"));
}

#[test]
fn energy_ranking_keeps_its_original_phase_when_the_theme_changes() {
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.state
        .show_performance(taskmanager_core::SeriesId::SystemPower);
    h.frame();
    advance(&mut h, 250);
    let demand = h.label_text("energy-heading");
    h.click("energy-switch");
    advance(&mut h, 60);
    h.state.toggle_theme();
    h.frame();
    assert_eq!(h.label_text("energy-heading"), demand);
    advance(&mut h, 58);
    assert_eq!(h.label_text("energy-heading"), "Interrupt wakeups/sec");
    advance(&mut h, 100);
    h.click("energy-idle");
    advance(&mut h, 60);
    h.state.toggle_theme();
    h.frame();
    assert_eq!(h.label_text("energy-heading"), "Interrupt wakeups/sec");
    h.click("energy-idle");
    advance(&mut h, 80);
    assert_eq!(h.label_text("energy-heading"), "Interrupt wakeups/sec");
    h.click("energy-idle");
    advance(&mut h, 60);
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert_eq!(h.label_text("energy-heading"), "Package idle wakeups/sec");
}

#[test]
fn rebuilding_during_a_fade_preserves_the_painted_reading_and_next_frame() {
    use agg_gui::{widget::find_widget_by_type, Framebuffer, GfxCtx};
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.click("top-process-0");
    h.click("process-properties");
    advance(&mut h, 450);
    let deadline = |h: &Harness| {
        find_widget_by_type(h.app.root(), "ProcessDetails")
            .unwrap()
            .next_draw_deadline()
    };
    let reading = |h: &mut Harness| {
        let bounds = h.rect("property-switch-rate");
        let width = h.size.width as usize;
        let mut fb = Framebuffer::new(width as u32, h.size.height as u32);
        h.app.paint(&mut GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        let top = (h.size.height - bounds.y - bounds.height) as usize;
        let mut data = Vec::new();
        for y in top + 1..top + bounds.height as usize - 1 {
            let start = (y * width + bounds.x as usize + 3) * 4;
            data.extend_from_slice(&pixels[start..start + 28 * 4]);
        }
        data
    };
    h.click("property-page-ins-toggle");
    advance(&mut h, 50);
    let before = reading(&mut h);
    let next = deadline(&h).expect("fade scheduled");
    h.state.edit_settings(|s| s.per_core = !s.per_core);
    h.frame();
    assert!(before == reading(&mut h), "same time, different opacity");
    assert_eq!(deadline(&h), Some(next));
    clock::advance(next - clock::now());
    h.frame();
    assert!(
        before != reading(&mut h),
        "reading did not fade on the next frame"
    );
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    assert!(h.visible("property-page-in-rate"));
    assert_eq!(deadline(&h), None);
}
