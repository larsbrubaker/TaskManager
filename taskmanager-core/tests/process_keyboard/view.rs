//! The current row stays in view when the list gives up space, to the
//! details panel or a smaller window, unless the user had scrolled it away.
use super::*;

/// The page as painted, as rows of RGBA pixels from the top.
fn pixels(h: &mut Harness) -> Vec<u8> {
    let (w, height) = (h.size.width as u32, h.size.height as u32);
    let mut fb = agg_gui::Framebuffer::new(w, height);
    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
    fb.pixels_flipped()
}

/// How many pixels of the selected row's height are in view, counted in a
/// column free of text. Only that row is blue, also where the list fades out
/// at its edges.
fn marked(h: &mut Harness) -> usize {
    let image = pixels(h);
    let table = h.rect("process-table");
    let x = (table.x + table.width - 3. - 115. - 129. - 30.) as usize;
    let top = (h.size.height - table.y - table.height + 3. + 33.) as usize;
    let bottom = (h.size.height - table.y - 3.) as usize;
    (top..bottom)
        .filter(|y| {
            let at = (y * h.size.width as usize + x) * 4;
            i32::from(image[at + 2]) - i32::from(image[at]) > 15
        })
        .count()
}

fn shown(h: &mut Harness) -> bool {
    marked(h) >= 25
}

/// A long list with the first process selected.
fn long_list(motion: Motion) -> Harness {
    let mut h = open_view(0, &many());
    h.state.edit_settings(|s| s.motion = motion);
    h.frame();
    clock::advance(Duration::from_millis(500));
    focus_list(&mut h);
    assert_eq!(marked(&mut h), 0);
    press(&mut h, Key::Home);
    assert!(shown(&mut h));
    h
}

/// The top five rows as painted, to tell whether the list scrolled.
fn top_rows(h: &mut Harness) -> Vec<u8> {
    let image = pixels(h);
    let table = h.rect("process-table");
    let width = h.size.width as usize;
    let top = (h.size.height - table.y - table.height + 36.) as usize;
    let left = table.x as usize + 4;
    (top..top + 130)
        .flat_map(|y| image[(y * width + left) * 4..][..400].to_vec())
        .collect()
}

#[test]
fn opening_properties_keeps_the_bottom_row_in_view_at_every_step() {
    let _time = clock::scoped_virtual(None);
    let mut h = long_list(Motion::Fps60);
    press(&mut h, Key::PageDown);
    let pid = selected(&h);
    let height = h.rect("process-table").height;
    assert!(shown(&mut h));
    press(&mut h, Key::Enter);
    let mut rows = many();
    let own = rows.iter().position(|r| Some(r.0) == pid).unwrap();
    for step in 0..20u64 {
        clock::advance(Duration::from_millis(16));
        // While the panel slides, for 210 ms. A resort after that is no loss of
        // space, and moves the row without the list following.
        if step % 3 == 0 && step <= 12 {
            // Down three places in the live order.
            rows[own].3 -= 3.;
            ingest(&h.state, 2 + step, &rows);
        }
        h.frame();
        assert_eq!(selected(&h), pid);
        assert!(shown(&mut h), "step {step}");
    }
    assert_eq!(h.rect("process-table").height, height - 144.);
    // It has room again when the panel closes.
    h.click("process-properties");
    for step in 0..20 {
        clock::advance(Duration::from_millis(16));
        h.frame();
        assert!(shown(&mut h), "closing, step {step}");
    }
}

#[test]
fn opening_properties_at_once_keeps_the_bottom_row_in_view() {
    let _time = clock::scoped_virtual(None);
    for button in [false, true] {
        let mut h = long_list(Motion::Off);
        press(&mut h, Key::PageDown);
        let height = h.rect("process-table").height;
        if button {
            h.click("process-properties");
        } else {
            press(&mut h, Key::Enter);
        }
        assert_eq!(h.rect("process-table").height, height - 144.);
        assert!(shown(&mut h), "button: {button}");
    }
}

#[test]
fn a_row_scrolled_out_of_view_does_not_pull_the_list_back() {
    let _time = clock::scoped_virtual(None);
    for motion in [Motion::Fps60, Motion::Off] {
        // Below the view, then above it.
        for (wheel, pages) in [(4., 2), (-14., 1)] {
            let mut h = long_list(motion);
            for _ in 0..pages {
                press(&mut h, Key::PageDown);
            }
            let table = h.rect("process-table");
            let y = h.size.height - table.y - table.height / 2.;
            h.app.on_mouse_move(table.x + 80., y);
            h.app.on_mouse_wheel(table.x + 80., y, wheel);
            // Off the list again, where it would tint a row.
            h.app.on_mouse_move(1., 1.);
            for _ in 0..40 {
                clock::advance(Duration::from_millis(16));
                h.frame();
            }
            assert_eq!(marked(&mut h), 0, "wheel {wheel}");
            let before = top_rows(&mut h);
            press(&mut h, Key::Enter);
            for _ in 0..20 {
                clock::advance(Duration::from_millis(16));
                h.frame();
            }
            assert_eq!(h.rect("process-table").height, table.height - 144.);
            assert!(top_rows(&mut h) == before, "{motion:?}, wheel {wheel}");
        }
    }
}

#[test]
fn a_smaller_window_keeps_the_current_process_or_group_in_view() {
    let _time = clock::scoped_virtual(None);
    let mut h = long_list(Motion::Off);
    press(&mut h, Key::PageDown);
    for height in [660., 600., 520.] {
        h.size = Size::new(1100., height);
        h.frame();
        assert!(shown(&mut h), "{height}");
    }
    // One process for each of many owners, all collapsed.
    let mut rows = many();
    for row in &mut rows {
        row.2 = Box::leak(format!("user {}", row.0).into_boxed_str());
    }
    let mut h = open(Page::Users, &rows);
    focus_list(&mut h);
    press(&mut h, Key::End);
    h.size = Size::new(1100., 600.);
    h.frame();
    // The bottom row is still the last owner: a click opens that one.
    click_bottom(&mut h);
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(100 + MANY as u32 - 1));
}
