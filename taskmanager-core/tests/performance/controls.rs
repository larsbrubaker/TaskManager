//! A pointer can stay down across multiple telemetry updates.
use super::*;
use agg_gui::{Modifiers, MouseButton};

fn hold(h: &mut Harness, id: &str) {
    let button = h.rect(id);
    let x = button.x + button.width / 2.;
    let y = h.size.height - button.y - button.height / 2.;
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    for _ in 0..2 {
        h.mark("performance-value");
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
        assert!(!h.is_marked("performance-value"), "live value must refresh");
        assert_eq!(button, h.rect(id));
    }
    h.app
        .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    h.frame();
    clock::advance(Duration::from_millis(350));
    h.frame();
}

#[test]
fn cpu_selection_survives_samples_mid_press() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state);
    assert!(h.visible("core-9"));
    hold(&mut h, "cpu-overall");
    assert!(!h.visible("core-9"));
    hold(&mut h, "cpu-mode");
    assert!(h.visible("core-9"));
}

#[test]
fn transfer_units_and_destinations_survive_samples_mid_press() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (device, plot, link, page) in [
        (
            SeriesId::DiskRead("disk0".into()),
            "disk-size-plot",
            "storage-details",
            Page::Performance,
        ),
        (
            SeriesId::NetRx("en0".into()),
            "packet-size-plot",
            "connection-details",
            Page::Connections,
        ),
    ] {
        let state = AppState::new();
        state.start_interactive_demo();
        state.show_performance(device);
        let mut h = Harness::with_state(state);
        hold(&mut h, "transfer-sizes");
        assert!(h.visible(plot));
        if page == Page::Performance {
            assert!(!h.visible(link));
        } else {
            hold(&mut h, link);
        }
        assert_eq!(h.state.page(), page);
    }
}
