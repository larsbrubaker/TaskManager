//! Section motion through the mounted Settings page.
use super::*;

#[test]
fn section_navigation_is_interruptible_and_keeps_controls_mounted() {
    let _time = clock::scoped_virtual(None);
    let mut h = settings();
    h.mark("pref-smooth");
    let start = h.rect("pref-smooth").y;
    let bar = h.rect("jump-window");
    h.click("jump-window");
    clock::advance(Duration::from_millis(65));
    h.frame();
    let mid = h.rect("pref-smooth").y;
    assert!(mid > start + 40.);
    h.click("jump-appearance");
    clock::advance(Duration::from_millis(50));
    h.frame();
    let returning = h.rect("pref-smooth").y;
    assert!(returning > start && returning < mid);
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert_eq!(h.rect("pref-smooth").y, start);
    assert_eq!(h.rect("jump-window"), bar);
    assert!(h.is_marked("pref-smooth"));
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert!(h.rect("settings-preview-range").y < bar.y);
    assert!(h.rect("pref-span").y > 36.);
    h.click("jump-appearance");
    clock::advance(Duration::from_millis(50));
    h.frame();
    h.app.on_mouse_wheel(580., 440., -160.);
    h.frame();
    let wheel = h.rect("pref-smooth").y;
    clock::advance(Duration::from_millis(500));
    h.frame();
    assert!(h.rect("pref-smooth").y >= wheel - 1.);
}

#[test]
fn resize_during_section_navigation_preserves_the_visible_frame() {
    use taskmanager_core::settings::Motion;
    let _clock = clock::scoped_virtual(None);
    for motion in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        for (start, end) in [(950., 600.), (600., 950.)] {
            let mut h = settings();
            h.state.edit_settings(|p| p.motion = motion);
            h.size.height = start;
            h.frame();
            h.mark("pref-smooth");
            let offset = |h: &Harness| h.rect("pref-smooth").y - h.rect("jump-about").y;
            let top = offset(&h);
            h.click("jump-about");
            clock::advance(Duration::from_millis(102));
            h.frame();
            let before = offset(&h);
            assert!(before > top + 10.);
            h.size.height = end;
            h.frame();
            assert!(
                (offset(&h) - before).abs() <= 1.,
                "{motion:?} {start} to {end}: {before} -> {}",
                offset(&h)
            );
            clock::advance(Duration::from_millis(35));
            h.frame();
            assert!(offset(&h) > before);
            clock::advance(Duration::from_millis(245));
            h.frame();
            let destination = offset(&h);
            h.size.height = start;
            h.frame();
            assert!((offset(&h) - destination - (end - start)).abs() <= 1.);
            assert!(h.is_marked("pref-smooth"));
        }
    }
}

#[test]
fn dragging_floating_settings_during_a_jump_preserves_the_painted_content() {
    use agg_gui::{Framebuffer, GfxCtx, MouseButton};
    let _clock = clock::scoped_virtual(None);
    let mut h = settings();
    h.state.edit_settings(|p| {
        p.floating_settings = true;
        p.motion = taskmanager_core::settings::Motion::Fps60;
    });
    h.state.set_page(Page::Summary);
    h.frame();
    h.click("settings-button");
    clock::advance(Duration::from_millis(400));
    h.frame();
    h.click("jump-about");
    clock::advance(Duration::from_millis(102));
    h.frame();
    let window = |h: &Harness| {
        agg_gui::widget::find_widget_by_type(h.app.root(), "Window")
            .unwrap()
            .bounds()
    };
    let w = window(&h);
    let (x, y) = (w.x + w.width / 2., h.size.height - w.y - 2.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, MouseButton::Left, Default::default());
    h.frame();
    // Sample inside the viewport, clear of the scrollbar, frame and edge fades.
    let rendered = |h: &mut Harness| {
        let mut fb = Framebuffer::new(1100, 700);
        h.app.paint(&mut GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        let left = w.x as usize + 40;
        let top = (h.size.height - w.y - w.height) as usize + 90;
        let mut crop = Vec::new();
        for row in top..top + 180 {
            let base = (row * 1100 + left) * 4;
            crop.extend_from_slice(&pixels[base..base + 640 * 4]);
        }
        crop
    };
    let start = h.rect("pref-smooth").y;
    for dy in [80., 140., 100., 160.] {
        let before = rendered(&mut h);
        h.app.on_mouse_move(x, y - dy);
        h.frame();
        assert_eq!(window(&h).height, w.height - dy);
        assert!(before == rendered(&mut h), "viewport jumped at {dy}");
        clock::advance(Duration::from_millis(17));
        h.frame();
        assert!(before != rendered(&mut h), "animation stalled at {dy}");
    }
    h.app
        .on_mouse_up(x, y - 160., MouseButton::Left, Default::default());
    assert!(h.rect("pref-smooth").y > start);
    clock::advance(Duration::from_millis(210));
    h.frame();
    let end = h.rect("pref-smooth").y;
    clock::advance(Duration::from_millis(200));
    h.frame();
    assert_eq!(h.rect("pref-smooth").y, end);
}

#[test]
fn graph_preview_uses_spare_height_without_displacing_the_last_control() {
    let _clock = clock::scoped_virtual(None);
    let mut h = settings();
    h.state
        .edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    h.click("jump-graphs");
    h.mark("pref-smooth");
    let compact = h.rect("settings-preview-graph");
    for height in [790., 980., 790.] {
        h.size.height = height;
        h.frame();
        let graph = h.rect("settings-preview-graph");
        assert!(
            graph.height >= compact.height + 70.,
            "{compact:?} -> {graph:?}"
        );
        assert!(
            (graph.y + graph.height - compact.y - compact.height - (height - 700.)).abs() <= 1.
        );
        assert!(h.rect("pref-interval").y > 36.);
        assert!(h.is_marked("pref-smooth"));
    }
    h.size.height = 700.;
    h.frame();
    assert_eq!(h.rect("settings-preview-graph"), compact);
}

#[test]
fn pinned_about_stays_at_the_bottom_while_preview_height_changes() {
    let _clock = clock::scoped_virtual(None);
    let mut h = settings();
    h.state
        .edit_settings(|p| p.motion = taskmanager_core::settings::Motion::Off);
    h.size.height = 770.;
    h.frame();
    h.click("jump-about");
    let bottom = h.rect("pref-smooth").y;
    for height in [740., 755., 730.] {
        h.size.height = height;
        h.frame();
        assert!((h.rect("pref-smooth").y - bottom).abs() <= 1.);
    }
}
