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
