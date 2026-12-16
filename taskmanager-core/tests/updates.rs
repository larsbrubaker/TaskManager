//! Drive the complete release UI with injected replies. No browser or network.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};
use taskmanager_core::{
    state::updates::{Status, RELEASES},
    AppState, Page,
};

fn desktop() -> AppState {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.enable_desktop(None);
    s.set_page(Page::Settings);
    s
}
fn render(state: &AppState) -> Harness {
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.app.on_mouse_wheel(600., 440., -2500.);
    clock::advance(Duration::from_secs(1));
    h.frame();
    h
}
fn release(tag: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"html_url":"https://example.invalid/ignore"})).unwrap()
}
#[test]
fn check_survives_navigation_and_dismissal_preserves_the_release() {
    let _t = clock::scoped_virtual(None);
    let state = desktop();
    let requests = Rc::new(RefCell::new(vec![]));
    let pending = requests.clone();
    let links = Rc::new(RefCell::new(Vec::new()));
    let opened = links.clone();
    state.enable_updates(
        move || {
            let (tx, rx) = mpsc::channel();
            pending.borrow_mut().push(tx);
            Ok(rx)
        },
        move |url| {
            opened.borrow_mut().push(url.to_owned());
            Ok(())
        },
    );
    let mut h = render(&state);
    assert!(requests.borrow().is_empty());
    h.mark("check-updates");
    h.click("pref-auto-update");
    assert!(state.settings().check_at_launch);
    assert!(h.is_marked("check-updates"));
    assert!(requests.borrow().is_empty());
    h.click("check-updates");
    assert_eq!(h.label_text("updates-status"), "Checking GitHub…");
    assert!(!h.visible("check-updates"));
    state.check_updates();
    state.poll_updates();
    assert_eq!(requests.borrow().len(), 1);
    state.show_summary();
    h.frame();
    requests.borrow()[0].send(Ok(release("v99.1.0"))).unwrap();
    state.poll_updates();
    h.frame();
    assert!(h.visible("update-available"));
    let badge = h.rect("update-available");
    assert!(badge.x > 650. && badge.x + badge.width < 1100., "{badge:?}");
    h.click("dismiss-update");
    assert!(!h.visible("update-available"));
    assert!(links.borrow().is_empty());
    state.show_settings();
    h.frame();
    h.app.on_mouse_wheel(600., 440., -2500.);
    clock::advance(Duration::from_secs(1));
    h.frame();
    assert!(h.label_text("updates-status").contains("v99.1.0"));
    h.click("view-update");
    assert_eq!(*links.borrow(), [format!("{RELEASES}/tag/v99.1.0")]);
    assert_eq!(state.page(), Page::Settings);
}

#[test]
fn startup_check_retries_after_disconnect_and_malformed_data() {
    let _t = clock::scoped_virtual(None);
    let state = desktop();
    state.edit_settings(|s| s.check_at_launch = true);
    let tries = Cell::new(0);
    state.enable_updates(
        move || {
            tries.set(tries.get() + 1);
            let (tx, rx) = mpsc::channel();
            match tries.get() {
                1 => {}
                2 => tx.send(Ok(b"invalid".to_vec())).unwrap(),
                _ => tx
                    .send(Ok(release(concat!("v", env!("CARGO_PKG_VERSION")))))
                    .unwrap(),
            }
            Ok(rx)
        },
        |_| panic!("no user action"),
    );
    assert!(matches!(state.update_status(), Status::Checking(_)));
    state.poll_updates();
    let mut h = render(&state);
    assert!(h.label_text("updates-status").contains("stopped"));
    h.click("check-updates");
    state.poll_updates();
    h.frame();
    assert!(h.label_text("updates-status").contains("Unexpected"));
    h.click("check-updates");
    state.poll_updates();
    h.frame();
    assert_eq!(state.update_status(), Status::Current);
    assert!(!h.visible("update-available"));
    assert!(!h.visible("view-update"));
}

#[test]
fn release_caption_eases_in_place_and_stops_immediately_with_motion_off() {
    use taskmanager_core::settings::Motion;
    let _time = clock::scoped_virtual(None);
    let state = desktop();
    state.enable_updates(
        || {
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(release("v99.1.0"))).unwrap();
            Ok(rx)
        },
        |_| Ok(()),
    );
    let mut h = render(&state);
    h.click("check-updates");
    state.poll_updates();
    h.frame();
    let rect = h.rect("updates-status");
    let pixels = |h: &mut Harness| {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        assert_eq!(h.rect("updates-status"), rect);
        let mut result = vec![];
        for y in rect.y as usize..(rect.y + rect.height) as usize {
            let start = (y * 1100 + rect.x as usize) * 4;
            result.extend_from_slice(&fb.pixels()[start..start + rect.width as usize * 4]);
        }
        result
    };
    h.mark("view-update");
    let first = pixels(&mut h);
    clock::advance(Duration::from_millis(60));
    h.frame();
    let middle = pixels(&mut h);
    assert!(first != middle);
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    let settled = pixels(&mut h);
    assert!(middle != settled);
    state.edit_settings(|p| p.motion = Motion::Fps120);
    h.frame();
    assert!(h.is_marked("view-update"));
    assert!(pixels(&mut h) == settled);
    clock::advance(Duration::from_secs(1));
    h.frame();
    assert!(pixels(&mut h) == settled);
    if let Ok(path) = std::env::var("TASKMANAGER_UPDATE_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
}
