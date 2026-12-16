//! Compare sampled storage counters with rates displayed in Performance.
use super::*;

/// Opt in with a directly attached system drive and working physical counters.
#[test]
fn physical_storage_reaches_performance() {
    if std::env::var_os("TASKMANAGER_CHECK_DISK").is_none() {
        return;
    }
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
    use taskmanager_core::{build_app, install_theme_and_fonts, AppState, SeriesId, ThemeChoice};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (provider, services) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let gap = producer.set_interval(GAP);
    let mut machine = (*producer.machine_info()).clone();
    machine.primary_ip = Reading::Unavailable;
    machine.machine_name = Reading::Unavailable;
    let drive = machine.system_disk().expect("physical system disk").clone();
    #[cfg(windows)]
    assert!(drive.id.starts_with("PhysicalDrive"), "{drive:?}");
    #[cfg(target_os = "macos")]
    assert!(drive.id.starts_with("disk"), "{drive:?}");
    assert!(drive.model.is_value() && drive.capacity.value().is_some_and(|n| *n > 0));
    eprintln!("Physical storage {drive:?}");
    let state = AppState::new();
    state.set_services(Arc::new(services));
    state.start_native(Arc::new(machine));
    state.set_theme(ThemeChoice::Dark);
    state.show_performance(SeriesId::DiskRead(drive.id.clone()));
    let mut app = build_app(&state, &install_theme_and_fonts(1.).expect("fonts"));
    let mut fb = Framebuffer::new(1100, 700);
    let preview = std::env::var_os("TASKMANAGER_DISK_PREVIEW");
    let mut measured = 0;
    let mut last = None;
    #[cfg(target_os = "macos")]
    let mut previous_counts = None;
    #[cfg(target_os = "macos")]
    let mut previous_events = None;
    for i in 0..if preview.is_some() { 61 } else { 10 } {
        if i > 0 {
            sleep(gap);
        }
        let snapshot = producer.tick(Instant::now()).expect("sample due");
        let disk = snapshot.disk(&drive.id).expect("stable identity");
        let total = *disk.total_read.value().expect("bytes read");
        if let Some(previous) = last {
            #[cfg(target_os = "macos")]
            {
                let expected = (total - previous) as f64 / snapshot.elapsed.as_secs_f64();
                assert_eq!(disk.read_bps, Reading::Value(expected));
            }
            #[cfg(windows)]
            {
                // PDH times its own collection interval.
                let rate = *disk.read_bps.value().expect("read rate");
                assert!(rate.is_finite() && rate >= 0.);
                assert!(total >= previous);
                assert_eq!(rate > 0., total > previous);
                assert!(disk
                    .active_pct
                    .value()
                    .is_some_and(|v| (0. ..=100.).contains(v)));
            }
        } else {
            assert!(disk.read_bps.is_unavailable() && disk.response_ms.is_unavailable());
        }
        last = Some(total);
        #[cfg(windows)]
        let activity = disk.active_pct;
        let ms = disk.response_ms;
        let latency = disk.latency_ms.unwrap_or_default();
        let ops = disk.iops.expect("operation counts");
        #[cfg(target_os = "macos")]
        {
            let counts = disk.operations.unwrap().map(|n| n.into_value().unwrap());
            if let Some(old) = previous_counts.replace(counts) {
                for i in 0..2 {
                    let rate = (counts[i] - old[i]) as f64 / snapshot.elapsed.as_secs_f64();
                    assert_eq!(ops[i], Reading::Value(rate));
                }
            }
        }
        #[cfg(target_os = "macos")]
        let counters = [
            (["Read requests", "Write requests"], disk.operations),
            (["Read errors", "Write errors"], disk.errors),
            (["Read retries", "Write retries"], disk.retries),
        ];
        #[cfg(target_os = "macos")]
        let events =
            [disk.errors, disk.retries].map(|pair| pair.unwrap().map(|n| n.into_value().unwrap()));
        #[cfg(target_os = "macos")]
        let seconds = snapshot.elapsed.as_secs_f64();
        state.ingest(snapshot);
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        #[cfg(windows)]
        if let Reading::Value(value) = activity {
            let label = find_widget_by_id(app.root(), "disk-activity")
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<Label>())
                .expect("live disk activity");
            assert_eq!(
                label.text_str(),
                taskmanager_core::format::format_percent(value.into())
            );
        }
        #[cfg(target_os = "macos")]
        for (names, pair) in counters {
            for (name, value) in names.into_iter().zip(pair.expect("driver statistics")) {
                let shown = find_widget_by_id(app.root(), &format!("stat-{name}"))
                    .and_then(|w| w.as_any())
                    .and_then(|a| a.downcast_ref::<Label>())
                    .expect("driver counter label");
                assert_eq!(
                    shown.text_str(),
                    taskmanager_core::format::format_count(*value.value().expect("counter"))
                );
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(previous) = previous_events.replace(events) {
            for (j, (metric, tab)) in [
                ("errors", "transfer-disk-errors"),
                ("retries", "transfer-retries"),
            ]
            .into_iter()
            .enumerate()
            {
                ui::click(&mut app, &mut fb, tab);
                for (k, direction) in ["Read", "Write"].into_iter().enumerate() {
                    let delta = events[j][k].checked_sub(previous[j][k]).unwrap();
                    let rate = (delta as f64 / seconds) as f32;
                    assert_eq!(
                        ui::text(&app, &format!("stat-{direction} {metric}/s")),
                        format!("{rate:.1}")
                    );
                }
            }
            ui::click(&mut app, &mut fb, "transfer-rates");
        }
        assert!(find_widget_by_id(app.root(), "disk-iops-plot").is_some());
        for (series, rate) in [
            SeriesId::DiskReadIops(drive.id.clone()),
            SeriesId::DiskWriteIops(drive.id.clone()),
        ]
        .into_iter()
        .zip(ops)
        {
            assert_eq!(
                state
                    .telemetry()
                    .unwrap()
                    .history()
                    .get(&series)
                    .unwrap()
                    .latest(),
                Some(rate.map(|n| n as f32))
            );
        }
        for (id, reading) in ["disk-read-latency", "disk-write-latency"]
            .into_iter()
            .zip(latency)
        {
            if let Reading::Value(ms) = reading {
                let shown = find_widget_by_id(app.root(), id)
                    .and_then(|w| w.as_any())
                    .and_then(|a| a.downcast_ref::<Label>())
                    .expect("latency chart");
                assert_eq!(shown.text_str(), format!("{ms:.2} ms"));
            }
        }
        if let Reading::Value(value) = ms {
            assert!(value.is_finite() && value >= 0.);
            #[cfg(target_os = "macos")]
            {
                let mut weighted = 0.;
                let mut rate = 0.;
                for (ops, ms) in ops.into_iter().zip(latency) {
                    let n = ops.into_value().unwrap();
                    assert_eq!(ms.is_value(), n > 0.);
                    weighted += n * f64::from(ms.into_value().unwrap_or(0.));
                    rate += n;
                }
                let mean = weighted / rate;
                assert!((mean - f64::from(value)).abs() <= mean * 1e-6);
            }
            let label = find_widget_by_id(app.root(), "disk-response")
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<Label>())
                .expect("live disk response time");
            assert_eq!(label.text_str(), format!("{value:.2} ms"));
            for (key, rate) in ["stat-Read IOPS", "stat-Write IOPS"].into_iter().zip(ops) {
                let shown = find_widget_by_id(app.root(), key)
                    .and_then(|w| w.as_any())
                    .and_then(|a| a.downcast_ref::<Label>())
                    .unwrap();
                assert_eq!(shown.text_str(), format!("{:.1}", rate.value().unwrap()));
            }
            measured += 1;
        }
    }
    assert!(measured > 0, "no timed I/O observed");
    eprintln!("{measured} response readings verified");
    if let Some(path) = std::env::var_os("TASKMANAGER_STORAGE_STATS") {
        sleep(Duration::from_millis(380));
        let mut tall = Framebuffer::new(1100, 1100);
        app.layout(Size::new(1100., 1100.));
        app.paint(&mut GfxCtx::new(&mut tall));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&tall.pixels_flipped(), 1100, 1100).unwrap(),
        )
        .unwrap();
    }
    if let Some(path) = preview {
        sleep(Duration::from_millis(380));
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
}

#[cfg(windows)]
#[test]
fn physical_disk_raw_counts_match_windows_rate_activity() {
    if std::env::var_os("TASKMANAGER_CHECK_PDH").is_none() {
        return;
    }
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    // The worker discovers physical devices before the first tick. Without
    // this step the provider can only return its mounted-volume fallback.
    let machine = producer.machine_info();
    let first = producer.force_sample(Instant::now());
    sleep(Duration::from_secs(1));
    let second = producer.force_sample(Instant::now());
    let mut checked = 0;
    for drive in &machine.disks {
        let old = first.disk(&drive.id).expect("initial disk sample");
        let disk = second.disk(&drive.id).expect("second disk sample");
        assert!(old.in_flight.is_some() && disk.in_flight.is_some());
        assert!(disk.avg_queue.is_some_and(|n| n.is_finite() && n >= 0.));
        let before = old.operations.expect("initial physical request counts");
        let after = disk.operations.expect("second physical request counts");
        let rates = disk.iops.expect("physical disk rates");
        let latency = disk.latency_ms.expect("physical disk latency");
        for i in 0..2 {
            let count = after[i].into_value().unwrap();
            let previous = before[i].into_value().unwrap();
            assert_eq!(rates[i].into_value().unwrap() > 0., count != previous);
            assert_eq!(latency[i].is_value(), count != previous);
        }
        checked += 1;
    }
    assert!(checked > 0, "no physical disk counters");
}
