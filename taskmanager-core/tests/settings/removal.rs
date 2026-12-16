//! Remove a drive before the Settings preview has crossed over to its new source.
use super::*;
use taskmanager_core::{
    telemetry::{DiskInfo, DiskSample},
    MachineInfo, Reading, Snapshot,
};

#[test]
fn removing_a_drive_during_a_preview_switch_never_shows_an_unrelated_drive() {
    let _clock = clock::scoped_virtual(None);
    for (removed, cpu) in [("Media", true), ("Media", false), ("Backup", false)] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        let mut machine = MachineInfo {
            disks: ["System", "Media", "Backup"]
                .map(|name| DiskInfo {
                    id: name.into(),
                    name: name.into(),
                    is_system: name == "System",
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        state.start_native(machine.clone().into());
        state.set_page(Page::Settings);
        state.edit_settings(|s| s.motion = Motion::Off);
        let mut sample = Snapshot::new(clock::now());
        sample.generation = 1;
        sample.disks = machine
            .disks
            .iter()
            .enumerate()
            .map(|(i, d)| DiskSample {
                id: d.id.clone(),
                read_bps: Reading::Value(1024. * (i + 1) as f64),
                ..Default::default()
            })
            .collect();
        state.ingest(sample.into());
        let mut h = Harness::with_state(state.clone());
        h.size = Size::new(1100., 700.);
        h.frame();
        h.click("jump-graphs");
        h.click("preview-disk");
        let next = |h: &mut Harness| {
            h.click("preview-device");
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
            h.app.on_key_down(Key::Enter, Modifiers::default());
            h.frame();
        };
        next(&mut h);
        state.edit_settings(|s| s.motion = Motion::Fps60);
        h.frame();
        if cpu {
            h.click("preview-cpu");
        } else {
            next(&mut h);
            assert_eq!(h.property("preview-device", "selected"), "2");
        }
        clock::advance(Duration::from_millis(50));
        h.frame();
        assert!(h.tooltip("settings-read").unwrap().starts_with("Media"));
        machine.disks.retain(|d| d.id != removed);
        state.reload_machine();
        state.finish_machine_reload(Some(machine.into()));
        let expected = if removed == "Media" {
            "Backup"
        } else {
            "Media"
        };
        for ms in [0, 50, 100, 100] {
            clock::advance(Duration::from_millis(ms));
            h.frame();
            if cpu {
                assert!(
                    h.visible("settings-cpu"),
                    "replacement drive flashed before CPU"
                );
                continue;
            }
            let actual = h.tooltip("settings-read").unwrap();
            assert!(
                actual.starts_with(expected),
                "lost {removed}, expected {expected}, saw {actual}"
            );
            assert_eq!(h.property("preview-device", "selected"), "1");
        }
    }
}

#[test]
fn last_drive_removal_fades_in_the_cpu_readout_unless_motion_is_off() {
    let _clock = clock::scoped_virtual(None);
    for (switching, motion) in [
        (true, Motion::Fps60),
        (false, Motion::Fps60),
        (false, Motion::Off),
    ] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        let mut machine = MachineInfo {
            disks: vec![DiskInfo {
                id: "A".into(),
                name: "Media".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        state.start_native(machine.clone().into());
        state.set_page(Page::Settings);
        state.edit_settings(|s| s.motion = Motion::Off);
        let mut sample = Snapshot::new(clock::now());
        sample.generation = 1;
        sample.disks.push(DiskSample {
            id: "A".into(),
            read_bps: Reading::Value(1024.),
            ..Default::default()
        });
        state.ingest(sample.into());
        let mut h = Harness::with_state(state.clone());
        h.size = Size::new(800., 600.);
        h.frame();
        h.click("jump-graphs");
        h.click("preview-disk");
        state.edit_settings(|s| s.motion = motion);
        h.frame();
        if switching {
            h.click("preview-cpu");
            clock::advance(Duration::from_millis(50));
            h.frame();
        }
        assert!(h.visible("settings-read"));
        machine.disks.clear();
        state.reload_machine();
        state.finish_machine_reload(Some(machine.into()));
        // Measure the contrast of the CPU text against the dark preview surface.
        let contrast = |h: &mut Harness, ms| {
            clock::advance(Duration::from_millis(ms));
            h.frame();
            assert!(!h.visible("settings-read"));
            let r = h.rect("settings-cpu");
            let mut fb = agg_gui::Framebuffer::new(800, 600);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let x = r.x.ceil() as usize * 4;
            let end = (r.x + r.width).floor() as usize * 4;
            let pixels = fb.pixels_flipped();
            let (low, high) = pixels
                .as_chunks::<3200>()
                .0
                .iter()
                .skip((600. - r.y - r.height).ceil() as usize)
                .take(r.height.floor() as usize)
                .flat_map(|row| row[x..end].as_chunks::<4>().0)
                .map(|p| u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]))
                .fold((u16::MAX, 0), |(lo, hi), v| (lo.min(v), hi.max(v)));
            high - low
        };
        let frames = [0, 50, 55, 100].map(|ms| contrast(&mut h, ms));
        let [first, middle, settled, later] = frames;
        assert!(settled > 0 && settled == later, "{frames:?}");
        if motion == Motion::Off {
            assert_eq!(frames, [settled; 4]);
        } else {
            assert!(
                first < middle && middle < settled,
                "switching {switching}: {frames:?}"
            );
        }
    }
}
