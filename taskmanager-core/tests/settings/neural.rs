//! Settings shows measured neural power alongside residency only when unambiguous.
use super::*;
use taskmanager_core::{
    language::Language,
    settings::Spacing,
    telemetry::{NpuInfo, NpuSample, SensorInfo, SensorKind, SensorSample},
    MachineInfo,
    Reading::{Unavailable, Value},
    Snapshot,
};

#[test]
fn paired_preview_shares_the_cursor_and_fades_without_moving_controls() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Settings);
    state.edit_settings(|p| p.motion = Motion::Fps60);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("jump-graphs");
    clock::advance(Duration::from_millis(450));
    h.frame();
    let position = h.rect("pref-span");
    h.click("preview-npu");
    clock::advance(Duration::from_millis(85));
    h.frame();
    assert!(h.visible("settings-cpu") && !h.visible("settings-npu-watts"));
    clock::advance(Duration::from_millis(40));
    h.frame();
    assert!(h.visible("settings-npu-watts") && !h.visible("settings-cpu"));
    assert_eq!(position, h.rect("pref-span"));
    state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    let plots = ["settings-npu-active-plot", "settings-npu-power-plot"];
    assert_linked(&mut h, plots);
    for (width, height, language) in [
        (1100., 700., Language::English),
        (800., 600., Language::Spanish),
    ] {
        h.size = Size::new(width, height);
        state.edit_settings(|p| {
            p.language = language;
            p.compress = true;
            p.spacing = Spacing::Px8;
        });
        h.frame();
        let [left, right] = plots.map(|id| h.rect(id));
        assert!(left.x + left.width < right.x);
        assert_eq!(left.height, right.height);
        assert!(left.height >= 72.);
        for id in [
            "settings-npu",
            "settings-npu-watts",
            "settings-preview-range",
        ] {
            assert_eq!(h.property(id, "ellipsis_active"), "false", "{id}");
        }
        let watts = h.rect("settings-npu-watts");
        assert!(watts.x >= right.x && watts.x + watts.width <= width);
        let active = h.rect("settings-npu");
        assert!(active.x + active.width <= left.x + left.width);
        state.edit_settings(|p| p.colored = false);
        h.frame();
        assert_eq!(h.rect("settings-npu-watts"), watts);
        state.edit_settings(|p| p.colored = true);
        h.frame();
        assert!(h.label_text("settings-npu-watts").ends_with(" W"));
        if let Some(dir) = std::env::var_os("TASKMANAGER_NPU_SETTINGS_PREVIEW") {
            let mut fb = agg_gui::Framebuffer::new(width as u32, height as u32);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::Path::new(&dir).join(format!("settings-npu-{language:?}.png")),
                agg_gui::screenshot::encode_png_rgba(
                    &fb.pixels_flipped(),
                    width as u32,
                    height as u32,
                )
                .unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
fn neural_preview_distinguishes_zero_gaps_and_ambiguous_power_in_replay() {
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    for (count, kind) in [
        (2, SensorKind::Power),
        (1, SensorKind::Temperature),
        (1, SensorKind::Power),
    ] {
        let state = AppState::new();
        state.start_native(
            MachineInfo {
                npus: (0..count)
                    .map(|i| NpuInfo {
                        id: format!("ane{i}"),
                        name: "Neural Engine".into(),
                        cores: Default::default(),
                        blocks: Value(2),
                    })
                    .collect(),
                sensors: vec![SensorInfo {
                    id: "ane/power".into(),
                    name: "Neural Engine".into(),
                    kind,
                }],
                ..Default::default()
            }
            .into(),
        );
        state.set_page(Page::Settings);
        state.edit_settings(|p| p.motion = Motion::Off);
        let sample = |generation, value| {
            clock::advance(Duration::from_secs(1));
            let mut s = Snapshot::new(clock::now());
            s.generation = generation;
            s.npus.push(NpuSample {
                id: "ane0".into(),
                active_pct: if generation == 4 {
                    Unavailable
                } else {
                    Value(25.)
                },
            });
            s.sensors.push(SensorSample {
                id: "ane/power".into(),
                kind,
                value,
            });
            state.ingest(s.into());
        };
        sample(1, Unavailable);
        let mut h = Harness::with_state(state.clone());
        h.click("jump-graphs");
        h.click("preview-npu");
        assert!(h.visible("settings-npu") && !h.visible("settings-npu-power-plot"));
        h.click("status-record");
        sample(2, Value(0.));
        h.frame();
        if count > 1 || kind != SensorKind::Power {
            assert!(!h.visible("settings-npu-power-plot"));
            continue;
        }
        assert_eq!(h.label_text("settings-npu-watts"), "Power draw  0.00 W");
        sample(3, Value(1.25));
        h.frame();
        assert_eq!(h.label_text("settings-npu-watts"), "Power draw  1.25 W");
        h.size = Size::new(800., 600.);
        state.edit_settings(|s| {
            s.display_font = taskmanager_core::settings::DisplayFont::CascadiaCode
        });
        sample(4, Unavailable);
        h.frame();
        h.click("status-stop");
        assert!(state.replaying());
        assert_eq!(
            h.property("settings-preview-range", "ellipsis_active"),
            "false"
        );
        assert!(h.label_text("settings-npu").ends_with("Unavailable"));
        assert!(h.visible("settings-npu-power-plot"));
        assert_eq!(
            h.label_text("settings-npu-watts"),
            "Power draw  Unavailable"
        );
    }
}
