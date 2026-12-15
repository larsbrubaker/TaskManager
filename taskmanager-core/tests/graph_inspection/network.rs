//! Local interface failures and discards have separate histories and cursor readouts.
use super::*;
use agg_gui::{Key, Modifiers};
use taskmanager_core::{
    telemetry::{NetInfo, NetSample, PacketSample},
    MachineInfo,
    Reading::*,
    Snapshot,
};

fn next(h: &mut Harness, n: usize) {
    h.click("preview-device");
    for _ in 0..n {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
}

#[test]
fn network_diagnostics_follow_capture_time_in_replay() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    let id = "en:3";
    state.start_native(
        MachineInfo {
            networks: vec![NetInfo {
                id: id.into(),
                name: "Ethernet".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .into(),
    );
    state.set_page(Page::Settings);
    state.edit_settings(|s| s.motion = Motion::Off);
    let sample = |generation, ms, n| {
        clock::advance(Duration::from_millis(ms));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.networks.push(NetSample {
            id: id.into(),
            packets: Some(PacketSample {
                errors: [Value(n), Unavailable],
                drops: [Value(0), Value(n * 2)],
                ..Default::default()
            }),
            ..Default::default()
        });
        state.ingest(s.into());
    };
    sample(1, 500, 1);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-network");
    assert!(!h.visible("preview-device"));
    h.click("status-record");
    sample(2, 500, 4);
    h.frame();
    next(&mut h, 1);
    assert_eq!(h.label_text("settings-rx-errors"), "Receive errors/s  6.0");
    assert!(h.label_text("settings-tx-errors").ends_with("Unavailable"));
    next(&mut h, 1);
    assert_eq!(h.label_text("settings-tx-drops"), "Send drops/s  12.0");
    sample(3, 2000, 5);
    h.frame();
    assert_eq!(h.label_text("settings-tx-drops"), "Send drops/s  1.0");
    h.click("status-stop");
    assert!(state.replaying());
    assert_eq!(h.label_text("settings-tx-drops"), "Send drops/s  1.0");
    h.click("status-play");
    assert!(!h.visible("preview-device"));
    clock::advance(Duration::from_millis(500));
    state.tick_recorder();
    h.frame();
    next(&mut h, 2);
    assert_eq!(h.label_text("settings-tx-drops"), "Send drops/s  12.0");
}

#[test]
fn network_diagnostics_fade_and_link_directions() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    h.frame();
    h.click("jump-graphs");
    settle(&mut h);
    h.click("preview-network");
    settle(&mut h);
    let n = state.telemetry().unwrap().machine().networks.len();
    for (steps, metric, old) in [
        (2 * n, "errors", "settings-byte-plot"),
        (n, "drops", "settings-rx-errors-plot"),
    ] {
        next(&mut h, steps);
        assert!(h.visible(old));
        settle(&mut h);
        let rx = format!("settings-rx-{metric}-plot");
        let tx = format!("settings-tx-{metric}-plot");
        assert_linked(&mut h, [&rx, &tx]);
        h.size = Size::new(800., 600.);
        state.edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
        h.frame();
        for key in [rx, tx] {
            assert_eq!(
                h.property(key.trim_end_matches("-plot"), "ellipsis_active"),
                "false"
            );
        }
        if let Some(prefix) = std::env::var_os("TASKMANAGER_NETWORK_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{metric}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        h.size = Size::new(1100., 700.);
        state.edit_settings(|s| s.language = taskmanager_core::language::Language::English);
        h.frame();
    }
}
