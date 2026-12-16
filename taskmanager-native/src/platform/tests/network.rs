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
    let baseline = producer.force_sample(Instant::now());
    state.ingest(baseline.clone());
    sleep(GAP);
    let sample = producer.force_sample(Instant::now());
    state.ingest(sample.clone());
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    let mut checked = 0;
    let mut active = 0;
    let mut diagnostics = 0;
    let mut multicast = 0;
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
        let Some(prior) = baseline.network(&net.id).and_then(|n| n.packets) else {
            continue;
        };
        let seconds = sample
            .taken_at
            .duration_since(baseline.taken_at)
            .as_secs_f64();
        for (metric, names, before, after) in [
            (
                "errors",
                ["Receive errors", "Send errors"],
                prior.errors,
                packets.errors,
            ),
            (
                "drops",
                ["Receive drops", "Send drops"],
                prior.drops,
                packets.drops,
            ),
            (
                "multicast",
                ["Multicast in", "Multicast out"],
                prior.multicast.unwrap_or_default(),
                packets.multicast.unwrap_or_default(),
            ),
        ] {
            let mut selected = false;
            for ((name, a), b) in names.into_iter().zip(before).zip(after) {
                let (Reading::Value(a), Reading::Value(b)) = (a, b) else {
                    continue;
                };
                let Some(delta) = b.checked_sub(a) else {
                    continue;
                };
                if !selected {
                    ui::click(&mut app, &mut fb, &format!("transfer-{metric}"));
                    selected = true;
                }
                if metric == "multicast" {
                    assert_eq!(ui::text(&app, &format!("stat-{name}")), format_count(b));
                    multicast += 1;
                } else {
                    diagnostics += 1;
                }
                let expected = (delta as f64 / seconds) as f32;
                assert_eq!(
                    ui::text(&app, &format!("stat-{name}/s")),
                    format!("{expected:.1}"),
                    "{} {name}",
                    net.id
                );
            }
        }
    }
    #[cfg(not(windows))]
    assert!(multicast > 0, "no comparable multicast counters");
    println!("Verified {multicast} multicast totals and rates");
    assert!(diagnostics > 0, "no comparable interface event counters");
    println!("Verified {diagnostics} directional interface error and drop rates");
    assert!(checked > 0, "no interface supplied a comparable MTU");
    println!("Verified MTU for {checked} interfaces and {active} active packet directions");
}
