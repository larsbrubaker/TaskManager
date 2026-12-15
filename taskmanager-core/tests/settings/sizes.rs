//! Average transfer sizes are per sample and per direction, including in replay.
use super::*;
use agg_gui::{Key, Modifiers};
use taskmanager_core::{
    telemetry::{DiskInfo, DiskSample, NetInfo, NetSample, PacketSample},
    MachineInfo,
    Reading::*,
    Snapshot,
};

fn choose(h: &mut Harness, menu: &str, steps: usize) {
    h.click(menu);
    for _ in 0..steps {
        h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    }
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
}

#[test]
fn sizes_follow_completed_operations_and_rewind_to_the_same_adapter() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    let drive = "drive:0";
    let nic = "nic:1";
    state.start_native(
        MachineInfo {
            disks: vec![DiskInfo {
                id: drive.into(),
                name: "SSD".into(),
                ..Default::default()
            }],
            networks: ["other", nic]
                .map(|id| NetInfo {
                    id: id.into(),
                    name: id.into(),
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        }
        .into(),
    );
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Off);
    let sample = |generation, count| {
        clock::advance(Duration::from_secs(1));
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.disks.push(DiskSample {
            id: drive.into(),
            read_bps: Value(8192.),
            write_bps: Value(0.),
            iops: Some([Value(count), Value(0.)]),
            ..Default::default()
        });
        s.networks.push(NetSample {
            id: nic.into(),
            rx_bps: Value(3000.),
            tx_bps: Unavailable,
            packets: Some(PacketSample {
                per_second: [Value(count), Value(3.)],
                ..Default::default()
            }),
            ..Default::default()
        });
        state.ingest(s.into());
    };
    sample(1, 0.);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    h.click("preview-disk");
    assert!(!h.visible("preview-disk-metric"));
    h.click("status-record");
    sample(2, 2.);
    h.frame();
    choose(&mut h, "preview-disk-metric", 1);
    assert_eq!(
        h.label_text("settings-disk-read-size"),
        "Avg read size  4.0 KB"
    );
    assert!(h
        .label_text("settings-disk-write-size")
        .ends_with("Unavailable"));
    h.click("preview-network");
    choose(&mut h, "preview-device", 2);
    assert_eq!(
        h.label_text("settings-packet-in-size"),
        "Avg packet in  1 500 B"
    );
    assert!(h
        .label_text("settings-packet-out-size")
        .ends_with("Unavailable"));
    sample(3, 0.);
    h.frame();
    assert!(h
        .label_text("settings-packet-in-size")
        .ends_with("Unavailable"));
    h.click("status-stop");
    assert!(state.replaying());
    h.click("status-play");
    assert!(h.tooltip("settings-receive").unwrap().starts_with(nic));
    h.click("preview-disk");
    assert!(h.visible("settings-read"));
    assert!(!h.visible("preview-disk-metric"));
    clock::advance(Duration::from_secs(1));
    state.tick_recorder();
    h.frame();
    choose(&mut h, "preview-disk-metric", 1);
    assert_eq!(
        h.label_text("settings-disk-read-size"),
        "Avg read size  4.0 KB"
    );
}

#[test]
fn size_previews_fade_in_place_and_link_both_directions() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Settings);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(500));
        h.frame();
    };
    h.click("jump-graphs");
    settle(&mut h);
    let adapters = state.telemetry().unwrap().machine().networks.len();
    for (tab, menu, steps, plots) in [
        (
            "preview-disk",
            "preview-disk-metric",
            3,
            [
                "settings-disk-read-size-plot",
                "settings-disk-write-size-plot",
            ],
        ),
        (
            "preview-network",
            "preview-device",
            adapters,
            [
                "settings-packet-in-size-plot",
                "settings-packet-out-size-plot",
            ],
        ),
    ] {
        h.click(tab);
        settle(&mut h);
        let pos = h.rect("pref-span");
        choose(&mut h, menu, steps);
        assert!(h.visible("settings-byte-plot"));
        settle(&mut h);
        assert_eq!(pos, h.rect("pref-span"));
        assert_linked(&mut h, plots);
        h.size = Size::new(800., 600.);
        state.edit_settings(|p| p.language = taskmanager_core::language::Language::Spanish);
        h.frame();
        for name in plots {
            let label =
                agg_gui::widget::find_widget_by_id(h.app.root(), name.trim_end_matches("-plot"))
                    .unwrap()
                    .as_any()
                    .unwrap()
                    .downcast_ref::<agg_gui::Label>()
                    .unwrap();
            assert_eq!(label.shown_text(), label.text_str());
        }
        if let Some(prefix) = std::env::var_os("TASKMANAGER_SIZE_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                format!("{}-{tab}.png", prefix.to_string_lossy()),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
            )
            .unwrap();
        }
        h.size = Size::new(1100., 700.);
        state.edit_settings(|p| p.language = taskmanager_core::language::Language::English);
        h.frame();
    }
}
