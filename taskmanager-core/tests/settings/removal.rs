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
