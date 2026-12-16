//! Tests of the native platform against the real machine the tests run on: a sample has
//! plausible values, our own process keeps a stable key, a child we spawn is keyed by a
//! fine-grained stamp, is ended through `end_process` and is then gone, and a stale key is
//! refused (PLAN §4.4).

use std::process::{Child, Command, Stdio};
use std::thread::sleep;

use super::*;
use processes::fallback_stamp;
#[cfg(target_os = "macos")]
use sysinfo::ProcessesToUpdate;
use taskmanager_core::process::ProcessRow;

/// Long enough between samples for sysinfo's CPU deltas.
const GAP: Duration = Duration::from_millis(300);

fn sample(provider: &mut NativeProvider) -> Snapshot {
    provider.sample(Instant::now())
}

fn row(snapshot: &Snapshot, pid: u32) -> Option<ProcessRow> {
    snapshot
        .processes
        .value()
        .and_then(|t| t.live_by_pid(taskmanager_core::Pid(pid)).cloned())
}

/// A child that sleeps for a while without output.
fn spawn_sleeper() -> Child {
    #[cfg(unix)]
    let mut command = Command::new("sleep");
    #[cfg(unix)]
    command.arg("30");
    #[cfg(windows)]
    let mut command = Command::new("ping");
    #[cfg(windows)]
    command.args(["-n", "30", "127.0.0.1"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn a sleeping child")
}

#[test]
fn provider_can_move_to_the_sampler_thread() {
    fn assert_send<T: Send>() {}
    assert_send::<NativeProvider>();
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<NativeServices>();
}

#[test]
fn a_real_sample_is_plausible() {
    let (mut provider, services) = native_platform();
    assert!(!services.is_demo());
    let info = provider.machine_info();
    assert!(info.cpu.logical_cores >= 1);
    assert!(info.memory.total.value().is_some_and(|t| *t > 0));

    let first = sample(&mut provider);
    assert!(
        first.cpu.total_pct.is_unavailable(),
        "first CPU load is not measured"
    );
    assert!(first.disks.iter().all(|d| d.read_bps.is_unavailable()));
    assert!(first.networks.iter().all(|n| n.rx_bps.is_unavailable()));
    sleep(GAP);
    let second = sample(&mut provider);
    assert!(second.elapsed >= GAP);

    let total = *second.cpu.total_pct.value().expect("CPU load measured");
    assert!((0.0..=100.0).contains(&total));
    assert_eq!(second.cpu.per_cpu.len(), info.cpu.logical_cores);
    // macOS only reports a nominal clock; it must not pose as the live speed.
    #[cfg(target_os = "macos")]
    assert!(second.cpu.frequency_mhz.is_unavailable());
    for core in &second.cpu.per_cpu {
        let util = *core.util_pct.value().expect("per-core load measured");
        assert!((0.0..=100.0).contains(&util));
        if let Some(kernel) = core.kernel_pct.value() {
            assert!(*kernel >= 0.0 && *kernel <= util);
        }
    }
    let memory = &second.memory;
    #[cfg(target_os = "macos")]
    for (start, next) in [
        (first.memory.swap_pages, memory.swap_pages),
        (first.memory.page_reuse, memory.page_reuse),
        (first.memory.compressor_pages, memory.compressor_pages),
    ] {
        assert_eq!(start, Some([Reading::Unavailable; 2]));
        assert!(next.is_some_and(|pair| pair.iter().all(Reading::is_value)));
    }
    let (used, total) = (memory.used.value().copied(), memory.total.value().copied());
    assert!(used.zip(total).is_some_and(|(u, t)| u <= t), "{memory:?}");
    assert!(second.uptime.is_value());
    assert!(second.thread_count.value().is_some_and(|n| *n > 0));
    for d in &second.disks {
        assert!(d.read_bps.value().is_some_and(|r| *r >= 0.0), "{d:?}");
    }
    let table = second.processes.value().expect("process listing");
    assert!(table.len() > 5);
    // macOS (kinfo_proc) and Linux (/proc) read a real stamp for every process, including
    // other users'; only Windows' protected processes fall back to whole seconds.
    #[cfg(unix)]
    assert!(
        lock(&services.shared).fallback_keys.is_empty(),
        "{} keys fell back to sysinfo seconds",
        lock(&services.shared).fallback_keys.len()
    );
    assert!(table
        .iter()
        .all(|r| r.cpu_pct.value().is_none_or(|c| (0.0..=100.0).contains(c))));
}

#[test]
fn our_own_process_keeps_its_key() {
    let (mut provider, _services) = native_platform();
    let me = std::process::id();
    let first = row(&sample(&mut provider), me).expect("we are listed");
    sleep(GAP);
    let second_snapshot = sample(&mut provider);
    let second = row(&second_snapshot, me).expect("still listed");
    assert_eq!(first.key, second.key);
    assert!(second.memory.value().is_some_and(|m| *m > 0));
    assert!(
        second.cpu_pct.is_value(),
        "seen twice, so its CPU share is measured"
    );
    assert!(second.user.is_value());
    let stamp = os::read_identity(me).expect("our own stamp").stamp;
    assert_eq!(second.key.start_time, stamp);
}

#[test]
fn a_spawned_child_is_keyed_finely_and_ended_by_key() {
    let (mut provider, services) = native_platform();
    let mut child = spawn_sleeper();
    let pid = child.id();
    let listed = row(&sample(&mut provider), pid).expect("child is listed");
    let identity = os::read_identity(pid).expect("child's stamp is readable");
    assert_eq!(listed.key, ProcessKey::new(pid, identity.stamp));
    assert!(
        !lock(&services.shared).fallback_keys.contains(&listed.key),
        "the child's key uses the OS stamp, not sysinfo's seconds"
    );
    #[cfg(target_os = "macos")]
    {
        // Microseconds: the whole seconds agree with sysinfo's start time.
        let mut sys = System::new();
        let spid = sysinfo::Pid::from_u32(pid);
        sys.refresh_processes(ProcessesToUpdate::Some(&[spid]), true);
        let secs = sys
            .process(spid)
            .expect("sysinfo sees the child")
            .start_time();
        assert_eq!(listed.key.start_time / 1_000_000, secs);
        assert_ne!(listed.key.start_time, fallback_stamp(secs));
    }

    services
        .end_process(listed.key, true)
        .expect("end the child");
    child.wait().expect("reap the child");
    assert_eq!(
        services.end_process(listed.key, true),
        Err(ActionError::NotFound)
    );
    assert!(row(&sample(&mut provider), pid).is_none_or(|r| r.key != listed.key));
}

#[test]
fn a_stale_key_is_refused() {
    let (mut provider, services) = native_platform();
    let mut child = spawn_sleeper();
    let pid = child.id();
    let listed = row(&sample(&mut provider), pid).expect("child is listed");
    let stale = ProcessKey::new(pid, listed.key.start_time.wrapping_add(1));
    assert_eq!(
        services.end_process(stale, false),
        Err(ActionError::IdentityChanged)
    );
    assert_eq!(
        services.end_process(stale, true),
        Err(ActionError::IdentityChanged)
    );
    assert!(
        child.try_wait().expect("query the child").is_none(),
        "still running"
    );
    services
        .end_process(listed.key, true)
        .expect("end the child");
    child.wait().expect("reap the child");
}

#[test]
fn open_url_only_opens_web_links() {
    let (_provider, services) = native_platform();
    assert_eq!(
        services.open_url("file:///etc/passwd"),
        Err(ActionError::Unsupported)
    );
    assert_eq!(
        services.open_url("/Applications/Calculator.app"),
        Err(ActionError::Unsupported)
    );
}

#[test]
fn health_reports_the_latest_sample() {
    let (mut provider, _services) = native_platform();
    sample(&mut provider);
    // A healthy machine is the norm; if a subsystem fails here, the text must say which.
    match provider.health() {
        ProviderHealth::Healthy => {}
        ProviderHealth::Degraded(why) => assert!(!why.is_empty()),
    }
}

#[test]
fn fallback_keys_are_never_acted_on() {
    let (_provider, services) = native_platform();
    let mut child = spawn_sleeper();
    let pid = child.id();
    // Pretend the provider could only key the child by sysinfo's whole seconds.
    let key = ProcessKey::new(pid, fallback_stamp(1_700_000_000));
    lock(&services.shared).fallback_keys.insert(key);
    assert_eq!(
        services.end_process(key, false),
        Err(ActionError::PermissionDenied)
    );
    assert_eq!(
        services.end_process(key, true),
        Err(ActionError::PermissionDenied)
    );
    assert!(
        child.try_wait().expect("query the child").is_none(),
        "still running"
    );
    child.kill().expect("kill the child");
    child.wait().expect("reap the child");
}

/// Another user's I/O counters are unreadable on Linux: their disk figures are gaps, not 0.
#[cfg(target_os = "linux")]
#[test]
fn unreadable_disk_io_is_unavailable() {
    // SAFETY: `geteuid` has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return; // root reads everything
    }
    let (mut provider, _services) = native_platform();
    sample(&mut provider);
    sleep(GAP);
    let snapshot = sample(&mut provider);
    let init = row(&snapshot, 1).expect("pid 1 is listed");
    assert!(std::fs::read("/proc/1/io").is_err());
    assert!(init.io_syscalls.is_none());
    assert!(init.disk_total_read.is_unavailable() && init.disk_read_bps.is_unavailable());
    let me = row(&snapshot, std::process::id()).expect("we are listed");
    assert!(me.disk_total_read.is_value());
}

/// Re-reading the machine facts mid-run must not reset the CPU load baseline (sysinfo's
/// `refresh_cpu_list` recreates its per-CPU state; `machine_info` must not call it). A
/// reset still yields an in-range since-boot average, so this guards the shape (load
/// stays a measured `Value` on every CPU) rather than proving the window.
#[test]
fn machine_info_between_samples_keeps_cpu_load_measured() {
    let (mut provider, _services) = native_platform();
    sample(&mut provider);
    sleep(GAP);
    let info = provider.machine_info();
    assert!(info.cpu.brand.is_value());
    // A quiet VM can legitimately be idle for every tick between reads.
    // Supply a short burst so this check actually exercises measured load.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(80) {
        std::hint::spin_loop();
    }
    sleep(GAP);
    let after = sample(&mut provider);
    let total = *after
        .cpu
        .total_pct
        .value()
        .expect("CPU load still measured");
    assert!(total > 0.0 && total <= 100.0, "{total}");
    assert!(after.cpu.per_cpu.iter().all(|c| c.util_pct.is_value()));
}

mod power;

#[test]
fn reveal_checks_identity_and_executable_without_opening_a_window() {
    let (mut provider, services) = native_platform();
    let pid = std::process::id();
    let me = row(&sample(&mut provider), pid).expect("own row");
    let path = me.exe.expect("own executable");
    assert_eq!(
        verified_executable(me.key, &path)
            .expect("verified")
            .to_string_lossy(),
        path
    );
    assert!(verified_executable(me.key, "unexpected path").is_err());
    let stale = ProcessKey::new(pid, me.key.start_time.wrapping_add(1));
    assert_eq!(
        verified_executable(stale, &path),
        Err(ActionError::IdentityChanged)
    );
    lock(&services.shared).fallback_keys.insert(me.key);
    let (tx, rx) = std::sync::mpsc::channel();
    services.reveal_executable(me.key, path, tx);
    assert_eq!(
        rx.recv().expect("reply"),
        Err(ActionError::PermissionDenied)
    );
}

/// Opt-in on machines with an exposed GPU activity counter.
#[test]
fn live_gpu_reaches_performance() {
    if std::env::var_os("TASKMANAGER_CHECK_GPU").is_none() {
        return;
    }
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
    use taskmanager_core::{build_app, install_theme_and_fonts, AppState, SeriesId, ThemeChoice};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (provider, services) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let gap = producer.set_interval(GAP);
    let mut machine = (*producer.machine_info()).clone();
    machine.machine_name = Reading::Unavailable;
    machine.primary_ip = Reading::Unavailable;
    let groups = machine.cpu.core_classes.clone();
    let gpu = machine.gpus.first().expect("GPU metadata").clone();
    let id = SeriesId::GpuUtil(gpu.id.clone());
    let state = AppState::new();
    state.set_services(Arc::new(services));
    state.start_native(Arc::new(machine));
    state.set_theme(ThemeChoice::Dark);
    state.show_performance(id.clone());
    let fonts = install_theme_and_fonts(1.).expect("fonts");
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    let panel_preview = std::env::var_os("TASKMANAGER_PROCESSOR_PREVIEW");
    let check_media = std::env::var_os("TASKMANAGER_CHECK_MEDIA").is_some();
    let mut peaks = [0f32; 2];
    let check_clusters = std::env::var_os("TASKMANAGER_CHECK_CLUSTERS").is_some();
    let frames = if panel_preview.is_some() || std::env::var_os("TASKMANAGER_GPU_PREVIEW").is_some()
    {
        61
    } else {
        12
    };
    for i in 0..frames {
        if i > 0 {
            sleep(gap);
        }
        let snapshot = producer.tick(Instant::now()).expect("sample due");
        if check_media {
            for (peak, key) in peaks.iter_mut().zip(["AVD", "AVE"]) {
                let id = format!("media/floor/{key}");
                let value = snapshot.sensor(&id).expect("media block").value;
                if i == 0 {
                    assert!(value.is_unavailable())
                } else {
                    let n = value.into_value().expect("valid voltage residency");
                    assert!((0.0..=100.).contains(&n));
                    *peak = peak.max(n);
                }
                eprintln!("{id} {value:?}");
            }
        }
        if check_clusters {
            assert!(groups.len() >= 2);
            for class in &groups {
                let id = format!("cpu/residency/{}", class.name);
                let reading = snapshot.sensor(&id).expect("cluster sensor").value;
                if i == 0 {
                    assert!(reading.is_unavailable());
                } else {
                    assert!(
                        reading.value().is_some_and(|v| (0.0..=100.).contains(v)),
                        "{id}: {reading:?}"
                    );
                }
                eprintln!("{id} {reading:?}");
            }
        }
        let actual = snapshot.gpu(&gpu.id).expect("stable GPU identity").clone();
        if cfg!(windows) && i == 0 {
            assert_eq!(actual.util_pct, Reading::Unavailable);
            state.ingest(snapshot);
            continue;
        }
        let peak = snapshot
            .gpus
            .iter()
            .filter_map(|g| g.util_pct.into_value())
            .filter(|v| (0.0..=100.).contains(v))
            .reduce(f32::max);
        let value = actual.util_pct.into_value().expect("measured activity");
        assert!((0.0..=100.).contains(&value));
        state.ingest(snapshot);
        assert_eq!(state.desktop_readings().gpu, peak.map(|v| v.round() as u8));
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        let label = find_widget_by_id(app.root(), "performance-value")
            .expect("live readout")
            .as_any()
            .and_then(|a| a.downcast_ref::<Label>())
            .expect("label");
        assert_eq!(
            label.text_str(),
            taskmanager_core::format::format_percent(value.into())
        );
        assert_eq!(
            state
                .telemetry()
                .unwrap()
                .history()
                .get(&id)
                .unwrap()
                .latest(),
            Some(actual.util_pct)
        );
        assert!(find_widget_by_id(app.root(), "gpu-util-plot").is_some());
        if let (Some(limit), Some(Reading::Value(used))) = (actual.shared_limit, actual.shared_used)
        {
            use taskmanager_core::format::format_bytes;
            assert!(limit > 0);
            let shown = find_widget_by_id(app.root(), "stat-Shared memory")
                .and_then(|w| w.as_any())
                .and_then(|w| w.downcast_ref::<Label>())
                .expect("shared allocation and DXGI limit");
            assert_eq!(
                shown.text_str(),
                format!("{} / {}", format_bytes(used), format_bytes(limit))
            );
            assert!(find_widget_by_id(app.root(), "gpu-shared-meter").is_some());
        }
        let memory = if actual.shared_used.is_some() {
            (SeriesId::GpuDedicated(gpu.id.clone()), "gpu-dedicated-plot")
        } else {
            (SeriesId::GpuMemory(gpu.id.clone()), "gpu-memory-plot")
        };
        for ((key, widget), bytes) in [
            (memory, actual.memory_used),
            (
                (SeriesId::GpuShared(gpu.id.clone()), "gpu-shared-plot"),
                actual.shared_used.unwrap_or_default(),
            ),
        ] {
            if let Reading::Value(bytes) = bytes {
                assert!(find_widget_by_id(app.root(), widget).is_some());
                let data = state.telemetry().unwrap();
                let sample = data.history().get(&key).unwrap().latest();
                assert_eq!(sample, Some(Reading::Value(bytes as f32)));
            }
        }
        if let Some(engines) = &actual.engines {
            for (widget, reading) in [
                ("gpu-renderer", engines.renderer_pct),
                ("gpu-tiler", engines.tiler_pct),
            ] {
                if let Reading::Value(n) = reading {
                    let shown = find_widget_by_id(app.root(), widget)
                        .and_then(|w| w.as_any())
                        .and_then(|a| a.downcast_ref::<Label>())
                        .expect("engine readout");
                    assert_eq!(
                        shown.text_str(),
                        taskmanager_core::format::format_percent(n.into())
                    );
                }
            }
        }
        for (kind, &value) in &actual.queues {
            let shown = find_widget_by_id(app.root(), &format!("gpu-{kind:?}"))
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<Label>())
                .expect("engine readout");
            assert_eq!(
                shown.text_str(),
                taskmanager_core::format::format_percent(value.into())
            );
        }
        eprintln!("GPU sample {i}: {actual:?}");
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_GPU_PREVIEW") {
        // Finish the final sample transition before comparing the image and labels.
        sleep(Duration::from_millis(390));
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    state.set_page(taskmanager_core::Page::Processor);
    if panel_preview.is_some() {
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        sleep(Duration::from_millis(390));
    }
    app.layout(Size::new(1100., 700.));
    app.paint(&mut GfxCtx::new(&mut fb));
    let check = |id: &str, reading: Reading<f32>| {
        if let Reading::Value(n) = reading {
            let shown = find_widget_by_id(app.root(), id)
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<Label>())
                .expect("processor engine readout");
            assert_eq!(
                shown.text_str(),
                taskmanager_core::format::format_percent(n.into())
            );
        }
    };
    let data = state.telemetry().unwrap();
    if check_clusters {
        for (index, class) in data.machine().cpu.core_classes.iter().enumerate() {
            let id = format!("cpu/residency/{}", class.name);
            let latest = data.latest().unwrap().sensor(&id).unwrap().value;
            assert!(latest.is_value());
            check(&format!("cluster-active-{index}"), latest);
        }
    }
    if check_media {
        for (peak, key) in peaks.into_iter().zip(["AVD", "AVE"]) {
            let id = format!("media/floor/{key}");
            let value = data.latest().unwrap().sensor(&id).unwrap().value;
            assert_eq!(
                data.history().get(&SeriesId::Sensor(id)).unwrap().latest(),
                Some(value)
            );
            check(&format!("media-{key}"), value);
            eprintln!("{key} peak {peak}");
        }
    }
    let last = data.latest().unwrap().gpu(&gpu.id).unwrap();
    if let Some(e) = &last.engines {
        check("processor-0-gpu-renderer", e.renderer_pct);
        check("processor-0-gpu-tiler", e.tiler_pct);
    }
    for (kind, &value) in &last.queues {
        check(&format!("processor-0-gpu-{kind:?}"), Reading::Value(value));
    }
    if let Some(path) = panel_preview {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    ui_thread::unbind_current_thread();
}

/// Opt in on a host with an active link. This reads existing OS counters
/// without sending traffic or printing interface names or addresses.
#[test]
fn live_link_speeds_match_sampled_interfaces() {
    if std::env::var_os("TASKMANAGER_CHECK_LINK").is_none() {
        return;
    }
    let (mut provider, _) = native_platform();
    let info = provider.machine_info();
    sample(&mut provider);
    sleep(GAP);
    let measured = sample(&mut provider);
    let mut found = false;
    for net in info.networks {
        if let Some((rx, tx)) = net.link_speeds() {
            let rates = measured
                .network(&net.id)
                .expect("interface with reported speed");
            assert!(rates.rx_bps.is_value() && rates.tx_bps.is_value());
            println!("Receive {rx} bit/s, send {tx} bit/s");
            found = true;
        }
    }
    assert!(found, "No interface reported a usable link speed");
}

#[cfg(target_os = "macos")]
#[test]
fn mac_process_counters_follow_the_same_task_across_ticks() {
    let (mut provider, _services) = native_platform();
    let me = std::process::id();
    let checked_sample = |provider: &mut NativeProvider| {
        let before = unix::own_cpu_split().unwrap();
        let p = row(&sample(provider), me).expect("test process");
        let after = unix::own_cpu_split().unwrap();
        let split = p.cpu_split.unwrap();
        eprintln!("getrusage {before:?} .. {after:?}, task {split:?}");
        // getrusage returns whole microseconds.
        for (lo, actual, hi) in [
            (before.user, split.user, after.user),
            (before.kernel, split.kernel, after.kernel),
        ] {
            assert!((lo..hi + Duration::from_micros(1)).contains(&actual));
        }
        p
    };
    let first = checked_sample(&mut provider);
    sleep(GAP);
    let second = checked_sample(&mut provider);
    assert_eq!(first.key, second.key);
    for p in [&first, &second] {
        assert!(p.threads.value().is_some_and(|&n| n > 0));
        let times = p.cpu_split.expect("own CPU breakdown");
        assert_eq!(p.cpu_time, Reading::Value(times.user + times.kernel));
        assert!(p.priority.is_value());
        assert!(p.page_faults.value().is_some_and(|&n| n > 0));
        assert!(p.peak_memory.value().is_some_and(|&n| n > 0));
        assert!(p.memory.value().is_some_and(|&n| n > 0));
        assert!(p.peak_memory.value() >= p.memory.value());
        assert!(p.uptime_secs.is_value());
        assert_eq!(
            p.arch.value().map(String::as_str),
            Some(std::env::consts::ARCH)
        );
        assert!(p.disk_total_read.is_value() && p.disk_total_written.is_value());
    }
    assert!(second.page_faults.value() >= first.page_faults.value());
    assert!(second.peak_memory.value() >= first.peak_memory.value());
    assert!(first.disk_read_bps.is_unavailable());
    assert!(second.disk_read_bps.is_value());
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn native_process_properties_include_priority_faults_and_resident_peak() {
    let (mut provider, _) = native_platform();
    let p = row(&sample(&mut provider), std::process::id()).expect("own process");
    assert!(p.threads.value().is_some_and(|&n| n > 0));
    let times = p.cpu_split.expect("own CPU breakdown");
    assert_eq!(p.cpu_time, Reading::Value(times.user + times.kernel));
    assert!(p.priority.is_value());
    assert!(p.page_faults.value().is_some_and(|&n| n > 0));
    assert!(p.peak_memory.value().is_some_and(|&n| n > 0));
    #[cfg(windows)]
    {
        assert!(p.private_memory.value().is_some_and(|&n| n > 0));
        assert_eq!(
            p.arch.value().map(String::as_str),
            Some(std::env::consts::ARCH)
        );
        assert!(p.disk_total_read.is_value() && p.disk_total_written.is_value());
        let mut stale = ProcessRow::new(ProcessKey::new(p.key.pid.0, p.key.start_time + 1), "old");
        let original = stale.clone();
        assert_eq!(os::sample_task(&mut stale), None);
        assert_eq!(stale, original);
    }
}

/// Use the production async inventory path without opening Finder. The
/// optional image contains driver names, so keep it in the local target tree.
#[cfg(target_os = "macos")]
#[test]
fn local_driver_panel() {
    if std::env::var_os("TASKMANAGER_CHECK_REPORTS").is_none() {
        return;
    }
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
    use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (_, services) = native_platform();
    let state = AppState::new();
    state.set_services(Arc::new(services));
    state.set_page(Page::Drivers);
    let fonts = install_theme_and_fonts(1.).unwrap();
    let mut app = build_app(&state, &fonts);
    let mut fb = Framebuffer::new(1100, 700);
    let start = Instant::now();
    loop {
        ui_thread::invoke_pending_actions();
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        if find_widget_by_id(app.root(), "driver-title").is_some() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "driver inventory did not appear"
        );
        sleep(Duration::from_millis(50));
    }
    for id in [
        "drivers-loaded",
        "drivers-wired",
        "driver-copy",
        "driver-note",
    ] {
        assert!(find_widget_by_id(app.root(), id).is_some(), "{id}");
    }
    let count = find_widget_by_id(app.root(), "drivers-loaded")
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<Label>()
        .unwrap();
    assert!(count.text_str().parse::<usize>().unwrap() > 0);
    let filter = agg_gui::widget::find_widget_screen_rect(app.root(), "drivers-filter-1").unwrap();
    let (x, y) = (
        filter.x + filter.width / 2.,
        700. - filter.y - filter.height / 2.,
    );
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    app.on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    app.on_mouse_move(0., 0.);
    app.layout(Size::new(1100., 700.));
    app.paint(&mut GfxCtx::new(&mut fb));
    for id in [
        "driver-index",
        "driver-size",
        "driver-refs",
        "driver-dependencies",
    ] {
        let shown = find_widget_by_id(app.root(), id)
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<Label>())
            .expect("loaded module field");
        assert!(!shown.text_str().is_empty());
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_LIVE_DRIVERS_PREVIEW") {
        sleep(Duration::from_millis(400));
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    ui_thread::unbind_current_thread();
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod artwork;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod block_size;
#[cfg(target_os = "linux")]
mod linux_cpu;
#[cfg(target_os = "linux")]
mod linux_desktop;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod load;
mod process_faults;
#[cfg(any(windows, target_os = "linux"))]
mod process_io;
#[cfg(any(target_os = "macos", windows))]
mod services;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod startup;
#[cfg(any(target_os = "macos", windows))]
mod storage;
#[cfg(target_os = "macos")]
mod system_calls;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(super) mod ui;

#[cfg(target_os = "macos")]
#[test]
fn process_artwork_worker_returns_visible_bundle_pixels_and_skips_plain_binaries() {
    let worker = inventory::process_icons().expect("icon thread");
    let finder = "/System/Library/CoreServices/Finder.app";
    worker.requests.send(finder.into()).unwrap();
    worker.requests.send("/bin/sh".into()).unwrap();
    let next = || {
        worker
            .results
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
    };
    let (path, artwork) = next();
    assert_eq!(path, finder);
    let icon = artwork.expect("Finder artwork");
    assert!(icon.pixels().as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    let (path, artwork) = next();
    assert_eq!(path, "/bin/sh");
    assert!(artwork.is_none());
}

mod network;
mod paging;

#[cfg(target_os = "macos")]
mod neural;
