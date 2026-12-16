//! Exercise graph opacity and reversal independently of the sample clock.
use super::*;
use agg_gui::clock;
use std::time::Duration;

#[test]
fn resource_fade_gives_both_graphs_equal_time_and_reverses_without_a_jump() {
    let _clock = clock::scoped_virtual(None);
    let mut mix = Mix::default();
    let mode = Motion::Fps60;
    let tick = |m: &mut Mix, millis| {
        clock::advance(Duration::from_millis(millis));
        m.advance([true; CHOICES.len()], mode);
    };
    mix.choose(Plot::Memory, mode);
    tick(&mut mix, 50);
    assert!(mix.shown == Plot::Cpu && (0.45..0.6).contains(&mix.opacity()));
    let before = mix.opacity();
    mix.choose(Plot::Cpu, mode);
    tick(&mut mix, 0);
    assert!((mix.opacity() - before).abs() < 1e-6);
    tick(&mut mix, 60);
    assert_eq!(mix.opacity(), 1.);
    mix.choose(Plot::Memory, mode);
    tick(&mut mix, 100);
    assert!(mix.shown == Plot::Cpu && mix.opacity() < 0.02);
    tick(&mut mix, 50);
    assert!(mix.shown == Plot::Memory && (0.3..0.5).contains(&mix.opacity()));
    tick(&mut mix, 60);
    assert_eq!(mix.opacity(), 1.);
}

#[test]
fn losing_a_pending_resource_restores_the_visible_graph_without_a_flash() {
    let _clock = clock::scoped_virtual(None);
    let mut mix = Mix::default();
    let mut choices = [true; CHOICES.len()];
    mix.choose(Plot::Memory, Motion::Off);
    mix.advance(choices, Motion::Off);
    mix.choose(Plot::Disk, Motion::Fps60);
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, Motion::Fps60);
    let before = mix.opacity();
    choices[Plot::Disk as usize] = false;
    mix.advance(choices, Motion::Fps60);
    assert!(mix.selected == Plot::Memory && mix.shown == Plot::Memory);
    assert!((mix.opacity() - before).abs() < 1e-6);
    clock::advance(Duration::from_millis(60));
    mix.advance(choices, Motion::Fps60);
    assert_eq!(mix.opacity(), 1.);
    assert!(mix.fade.is_none());
}

#[test]
fn a_removed_outgoing_drive_leaves_only_the_incoming_half_of_the_fade() {
    use crate::{telemetry::DiskInfo, MachineInfo};
    let _clock = clock::scoped_virtual(None);
    let mut machine = MachineInfo {
        disks: ["A", "B", "C"]
            .map(|id| DiskInfo {
                id: id.into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    let mut data = TelemetryState::with_default_capacity(machine.clone().into());
    let mut mix = Mix::default();
    let mode = Motion::Fps60;
    let choices = [true; CHOICES.len()];
    mix.refresh(&data, || false, mode);
    mix.choose(Plot::Disk, Motion::Off);
    mix.advance(choices, Motion::Off);
    mix.selected_ids[Plot::Disk as usize] = Some("overview:C".into());
    mix.transition(mode);
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, mode);
    assert_eq!(mix.shown_id.as_deref(), Some("overview:A"));
    machine.disks.remove(0);
    data.set_machine(machine.into());
    mix.refresh(&data, || false, mode);
    mix.advance(choices, mode);
    assert_eq!(mix.shown_id.as_deref(), Some("overview:C"));
    assert_eq!(mix.opacity(), 0.);
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, mode);
    assert!((0.4..0.6).contains(&mix.opacity()));
    clock::advance(Duration::from_millis(55));
    mix.advance(choices, mode);
    assert_eq!(mix.opacity(), 1.);
    assert!(mix.fade.is_none());
}

#[test]
fn an_idle_source_replacement_uses_only_the_incoming_frames() {
    use crate::{telemetry::DiskInfo, MachineInfo};
    let _clock = clock::scoped_virtual(None);
    let mut machine = MachineInfo {
        disks: ["A", "B"]
            .map(|id| DiskInfo {
                id: id.into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    let mut data = TelemetryState::with_default_capacity(machine.clone().into());
    let mut mix = Mix::default();
    let mode = Motion::Fps60;
    let choices = [true; CHOICES.len()];
    mix.refresh(&data, || false, mode);
    mix.choose(Plot::Disk, Motion::Off);
    mix.advance(choices, Motion::Off);
    assert_eq!(mix.shown_id.as_deref(), Some("overview:A"));
    machine.disks.remove(0);
    data.set_machine(machine.into());
    mix.refresh(&data, || false, mode);
    mix.advance(choices, mode);
    assert_eq!(mix.shown_id.as_deref(), Some("overview:B"));
    assert_eq!(mix.opacity(), 0.);
    assert!(mix.fade.as_ref().and_then(Transition::deadline).is_some());
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, mode);
    assert!((0.4..0.6).contains(&mix.opacity()));
    mix.advance(choices, Motion::Off);
    assert_eq!(mix.opacity(), 1.);
    assert!(mix.fade.is_none());
}

#[test]
fn losing_the_whole_tab_keeps_the_pending_destination_and_its_deadline() {
    let _clock = clock::scoped_virtual(None);
    let mut mix = Mix::default();
    let mut choices = [true; CHOICES.len()];
    let mode = Motion::Fps60;
    mix.choose(Plot::Disk, Motion::Off);
    mix.advance(choices, Motion::Off);
    mix.choose(Plot::Memory, mode);
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, mode);
    choices[Plot::Disk as usize] = false;
    mix.advance(choices, mode);
    assert!(mix.shown == Plot::Memory && mix.selected == Plot::Memory);
    assert_eq!(mix.opacity(), 0.);
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, mode);
    assert!((0.4..0.6).contains(&mix.opacity()));
    choices[Plot::Disk as usize] = true;
    clock::advance(Duration::from_millis(55));
    mix.advance(choices, mode);
    assert!(mix.shown == Plot::Memory && mix.fade.is_none());
    assert_eq!(mix.opacity(), 1.);
}

#[test]
fn rapid_choices_before_the_handoff_share_one_fade() {
    let _clock = clock::scoped_virtual(None);
    for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        let mut mix = Mix::default();
        let choices = [true; CHOICES.len()];
        mix.choose(Plot::Memory, mode);
        clock::advance(Duration::from_millis(40));
        mix.advance(choices, mode);
        let before = mix.opacity();
        // Two more inputs while the renderer is busy. Neither destination
        // has appeared, so the original CPU graph should keep fading out.
        clock::advance(Duration::from_millis(25));
        mix.choose(Plot::Disk, mode);
        clock::advance(Duration::from_millis(25));
        mix.choose(Plot::Network, mode);
        assert_eq!(mix.opacity(), before);
        clock::advance(Duration::from_millis(50));
        mix.advance(choices, mode);
        assert!(
            mix.shown == Plot::Network && (0.12..0.27).contains(&mix.opacity()),
            "{mode:?}"
        );
        assert_eq!(mix.revision, 1);
        clock::advance(Duration::from_millis(70));
        mix.advance(choices, mode);
        assert_eq!(mix.opacity(), 1.);
        assert!(mix.fade.is_none());
    }
}

#[test]
fn a_choice_after_a_suspended_frame_gets_a_fresh_fade() {
    let _clock = clock::scoped_virtual(None);
    let mut mix = Mix::default();
    let mode = Motion::Fps60;
    let choices = [true; CHOICES.len()];
    mix.choose(Plot::Memory, mode);
    clock::advance(Duration::from_secs(1));
    mix.choose(Plot::Disk, mode);
    mix.advance(choices, mode);
    assert!(mix.shown == Plot::Cpu);
    assert_eq!(mix.opacity(), 1.);
    clock::advance(Duration::from_millis(50));
    mix.advance(choices, mode);
    assert!((0.45..0.6).contains(&mix.opacity()));
    mix.choose(Plot::Network, Motion::Off);
    mix.advance(choices, Motion::Off);
    assert!(mix.shown == Plot::Network && mix.fade.is_none());
    assert_eq!(mix.opacity(), 1.);
}
