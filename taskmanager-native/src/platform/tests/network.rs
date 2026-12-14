//! Exercise interface counters through the native sampler and Performance grid.
use super::*;
use taskmanager_core::{
    build_app, format::format_count, install_theme_and_fonts, settings::Motion, AppState,
    SampleProducer, SeriesId,
};

#[test]
fn interface_drops_reach_performance() {
    // Only require a working network interface on hosts running this check.
    if std::env::var_os("TASKMANAGER_CHECK_DROPS").is_none() {
        return;
    }
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let state = AppState::new();
    let machine = producer.machine_info();
    state.start_native(machine.clone());
    state.edit_settings(|s| s.motion = Motion::Off);
    let first = producer.force_sample(Instant::now());
    state.ingest(first);
    sleep(GAP);
    let sample = producer.force_sample(Instant::now());
    state.ingest(sample.clone());
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    let mut checked = 0;
    for net in &machine.networks {
        let Some(packets) = sample.network(&net.id).and_then(|s| s.packets) else {
            continue;
        };
        let [Reading::Value(rx), Reading::Value(tx)] = packets.drops else {
            continue;
        };
        state.show_performance(SeriesId::NetRx(net.id.clone()));
        ui::frame(&mut app, &mut fb);
        assert_eq!(ui::text(&app, "stat-Interface"), net.id);
        assert_eq!(ui::text(&app, "stat-Receive drops"), format_count(rx));
        assert_eq!(ui::text(&app, "stat-Send drops"), format_count(tx));
        checked += 1;
    }
    assert!(checked > 0, "no interface supplied drop counts");
    println!("Verified both drop counters on {checked} interfaces");
}
