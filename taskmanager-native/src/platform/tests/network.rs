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

// Compare inventory with a second OS reader. No traffic is generated.
#[cfg(target_os = "macos")]
fn reference_mtu(name: &str) -> Option<u32> {
    let out = Command::new("/sbin/ifconfig").arg(name).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&out.stdout).ok()?;
    let mut fields = text.lines().next()?.split_whitespace();
    fields.find(|field| *field == "mtu")?;
    fields.next()?.parse().ok()
}

#[cfg(target_os = "linux")]
fn reference_mtu(name: &str) -> Option<u32> {
    let out = Command::new("ip")
        .args(["-j", "link", "show", "dev", name])
        .output()
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    u32::try_from(json[0]["mtu"].as_u64()?).ok()
}

#[cfg(windows)]
fn reference_mtu(name: &str) -> Option<u32> {
    Some(os::interface_row(name)?.Mtu)
}

#[test]
fn live_interface_mtu_and_packet_sizes_reach_performance() {
    if std::env::var_os("TASKMANAGER_CHECK_MTU").is_none() {
        return;
    }
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let state = AppState::new();
    let machine = producer.machine_info();
    state.start_native(machine.clone());
    state.edit_settings(|s| s.motion = Motion::Off);
    state.ingest(producer.force_sample(Instant::now()));
    sleep(GAP);
    let sample = producer.force_sample(Instant::now());
    state.ingest(sample.clone());
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    let mut checked = 0;
    let mut active = 0;
    for net in &machine.networks {
        let Some(mtu) = reference_mtu(&net.id).filter(|v| !matches!(*v, 0 | u32::MAX)) else {
            continue;
        };
        assert_eq!(net.mtu(), Some(mtu));
        state.show_performance(SeriesId::NetRx(net.id.clone()));
        ui::frame(&mut app, &mut fb);
        assert_eq!(ui::text(&app, "stat-Interface"), net.id);
        assert_eq!(
            ui::text(&app, "stat-MTU"),
            format!("{} B", format_count(mtu.into()))
        );
        checked += 1;
        let Some(current) = sample.network(&net.id) else {
            continue;
        };
        let Some(packets) = current.packets else {
            continue;
        };
        for ((label, bytes), rate) in [
            ("stat-Avg packet in", current.rx_bps),
            ("stat-Avg packet out", current.tx_bps),
        ]
        .into_iter()
        .zip(packets.per_second)
        {
            let expected = match (bytes, rate) {
                (Reading::Value(b), Reading::Value(p)) if p > 0. => {
                    active += 1;
                    format!("{} B", format_count((b / p).round() as u64))
                }
                _ => "Unavailable".to_owned(),
            };
            assert_eq!(ui::text(&app, label), expected);
        }
    }
    assert!(checked > 0, "no interface supplied a comparable MTU");
    println!("Verified MTU for {checked} interfaces and {active} active packet directions");
}
