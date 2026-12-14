//! Native paging checks against the host's own page activity counters.
use super::*;

#[cfg(target_os = "macos")]
#[test]
fn mac_page_counts_reach_memory_charts() {
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
    use taskmanager_core::{build_app, install_theme_and_fonts, AppState, SeriesId, ThemeChoice};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let gap = producer.set_interval(GAP);
    let mut machine = (*producer.machine_info()).clone();
    if let Ok(expected) = std::env::var("TASKMANAGER_CHECK_MEMORY_TYPE") {
        assert_eq!(machine.memory.kind, Reading::Value(expected));
    }
    let memory_kind = machine.memory.kind.clone();
    machine.primary_ip = Reading::Unavailable;
    machine.machine_name = Reading::Unavailable;
    let state = AppState::new();
    state.start_native(machine.into());
    state.set_theme(ThemeChoice::Dark);
    state.show_performance(SeriesId::MemoryUsed);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    let path = std::env::var_os("TASKMANAGER_PAGING_PREVIEW");
    for i in 0..if path.is_some() { 61 } else { 2 } {
        if i > 0 {
            sleep(gap);
        }
        let snapshot = producer.tick(Instant::now()).unwrap();
        let pool = snapshot.memory.free_pages.unwrap();
        let lists = snapshot.memory.page_lists.unwrap();
        let parts = [pool.free, pool.speculative, lists.active, lists.inactive]
            .map(|n| n.into_value().unwrap());
        assert_eq!(
            snapshot.memory.available,
            Reading::Value(parts.iter().sum())
        );
        let filled = snapshot.memory.zero_filled.unwrap();
        let [reactivated, purged] = snapshot.memory.page_reuse.unwrap();
        let [a, b] = snapshot.memory.swap_pages.unwrap();
        let [c, d] = snapshot.memory.compressor_pages.unwrap();
        let (ins, outs) = (snapshot.memory.page_ins, snapshot.memory.page_outs);
        let Some(taskmanager_core::telemetry::PageFaults::CopyOnWrite([total, cow])) =
            snapshot.memory.page_faults
        else {
            panic!("missing Mach page faults")
        };
        if i == 0 {
            assert_eq!([total, cow], [Reading::Unavailable; 2]);
        }
        state.ingest(snapshot);
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        for (id, label, bytes) in [
            ("pages-free", "Free", parts[0]),
            ("pages-speculative", "Speculative", parts[1]),
        ] {
            let value = taskmanager_core::format::format_bytes(bytes);
            assert_eq!(ui::text(&app, id), format!("{label}  {value}"));
        }
        if let Reading::Value(kind) = &memory_kind {
            let label = find_widget_by_id(app.root(), "memory-hardware")
                .and_then(|w| w.as_any())
                .and_then(|w| w.downcast_ref::<Label>())
                .unwrap();
            assert!(label.text_str().contains(kind));
        }
        if i == 0 {
            continue;
        }
        for (widget, name, value) in [
            ("Reactivated", "Reactivated", reactivated),
            ("Purged", "Purged", purged),
            ("Swap in", "In", a),
            ("Swap out", "Out", b),
            ("Compress", "Compress", c),
            ("Expand", "Expand", d),
            ("Page ins", "In", ins),
            ("Page outs", "Out", outs),
            ("Faults", "Total", total),
            ("COW", "COW", cow),
            ("Zero fill", "Zero fill", filled),
            ("Creation COW", "COW", cow),
        ] {
            let shown = find_widget_by_id(app.root(), &format!("stat-{widget}"))
                .and_then(|w| w.as_any())
                .and_then(|a| a.downcast_ref::<Label>())
                .unwrap();
            assert_eq!(
                shown.text_str(),
                format!(
                    "{name}  {}",
                    taskmanager_core::format::format_count(value.into_value().unwrap())
                )
            );
        }
    }
    if let Some(path) = path {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
}

#[cfg(windows)]
#[test]
fn windows_live_memory_and_kernel_counters() {
    use taskmanager_core::telemetry::PageFaults;
    if std::env::var_os("TASKMANAGER_CHECK_PDH").is_none() {
        return;
    }
    let (mut provider, _) = native_platform();
    let first = sample(&mut provider);
    assert!(matches!(
        first.cpu_demand,
        Some(taskmanager_core::telemetry::CpuDemand::Queued(
            Reading::Value(_)
        ))
    ));
    assert!(first.memory.page_faults.is_none());
    assert!(first.memory.page_ins.is_unavailable() && first.memory.page_outs.is_unavailable());
    sleep(std::time::Duration::from_secs(1));
    let second = sample(&mut provider);
    let Some(PageFaults::CopyOnWrite([total, copies])) = second.memory.page_faults else {
        panic!("missing PDH page faults");
    };
    assert!(total.is_value() && copies.is_value());
    let ram = &second.memory;
    let commit = ram.committed.into_value().unwrap();
    assert!(ram.commit_limit.unwrap().into_value().unwrap() > 0);
    assert!(ram.commit_peak.unwrap().into_value().unwrap() >= commit);
    assert!(second.memory.page_ins.is_value() && second.memory.page_outs.is_value());
    if let Some(n) = topology::windows_processor_count() {
        assert_eq!(second.cpu.per_cpu.len(), n);
        for processor in second.cpu.per_cpu {
            assert!(processor.kernel_pct.is_value());
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_psi_reaches_summary_and_history() {
    use taskmanager_core::{AppState, SeriesId};
    let (mut provider, _) = native_platform();
    let mut snapshot = sample(&mut provider);
    snapshot.generation = 1;
    assert!(matches!(
        snapshot.cpu_demand,
        Some(taskmanager_core::telemetry::CpuDemand::Runnable(
            Reading::Value(_)
        ))
    ));
    let resources = [
        ("cpu", SeriesId::CpuStall, snapshot.cpu_stall),
        ("io", SeriesId::IoStall, snapshot.io_stall),
    ];
    let state = AppState::new();
    state.start_native(Default::default());
    state.ingest(snapshot.into());
    let data = state.telemetry().unwrap();
    for (resource, id, stall) in resources {
        if std::env::var_os("TASKMANAGER_CHECK_PSI").is_some()
            || std::fs::read_to_string(format!("/proc/pressure/{resource}")).is_ok()
        {
            let stall = stall.expect("missing Linux stall measurement");
            assert!((0.0..=100.0).contains(&stall.pct));
            assert_eq!(
                data.history().get(&id).unwrap().latest(),
                Some(Reading::Value(stall.pct))
            );
        }
    }
}

/// Cross-check the host's own tools at the precision displayed in Performance.
/// Counts can change while launching vm_stat, so compare consecutive reports
/// only when the OS labels are stable across the sample.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn active_and_inactive_memory_reach_performance() {
    use taskmanager_core::{
        build_app, format::format_bytes, install_theme_and_fonts, AppState, SeriesId,
    };
    if std::env::var_os("TASKMANAGER_CHECK_PAGE_LISTS").is_none() {
        return;
    }
    #[cfg(target_os = "macos")]
    fn reference() -> [u64; 4] {
        let output = Command::new("/usr/bin/vm_stat").output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let size: u64 = text
            .split_once("page size of ")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let [active, inactive, file, purgeable] = [
            "Pages active:",
            "Pages inactive:",
            "File-backed pages:",
            "Pages purgeable:",
        ]
        .map(|key| {
            text.lines()
                .find_map(|s| s.strip_prefix(key))
                .unwrap()
                .trim()
                .trim_end_matches('.')
                .parse::<u64>()
                .unwrap()
                * size
        });
        [active, inactive, file + purgeable, purgeable]
    }
    #[cfg(target_os = "linux")]
    fn reference() -> [u64; 2] {
        let text = std::fs::read_to_string("/proc/meminfo").unwrap();
        ["Active:", "Inactive:"].map(|key| {
            let field = text.lines().find_map(|s| s.strip_prefix(key)).unwrap();
            field
                .trim()
                .strip_suffix(" kB")
                .unwrap()
                .parse::<u64>()
                .unwrap()
                * 1024
        })
    }
    let (mut provider, _) = native_platform();
    let state = AppState::new();
    state.start_native(Default::default());
    let mut expected = None;
    for generation in 1..=10 {
        let before = reference();
        let mut snapshot = Snapshot::new(Instant::now());
        snapshot.generation = generation;
        snapshot.memory = provider.sample_memory(&mut Vec::new());
        let after = reference();
        let lists = snapshot.memory.page_lists.unwrap();
        let values = [
            lists.active,
            lists.inactive,
            #[cfg(target_os = "macos")]
            snapshot.memory.cached,
            #[cfg(target_os = "macos")]
            snapshot.memory.purgeable.unwrap(),
        ]
        .map(|v| v.into_value().unwrap());
        state.ingest(snapshot.into());
        eprintln!("Memory bytes (active, inactive, plus cache and purgeable on macOS): {before:?} / {values:?} / {after:?}");
        if before.map(format_bytes) == after.map(format_bytes)
            && values.map(format_bytes) == after.map(format_bytes)
        {
            expected = Some(after.map(format_bytes));
            break;
        }
        sleep(GAP);
    }
    let readings = expected.expect("no stable OS reading at display precision");
    let [active, inactive, ..] = &readings;
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    state.show_performance(SeriesId::MemoryUsed);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    assert_eq!(ui::text(&app, "pages-active"), format!("Active  {active}"));
    assert_eq!(
        ui::text(&app, "pages-inactive"),
        format!("Inactive  {inactive}")
    );

    #[cfg(target_os = "macos")]
    {
        assert_eq!(
            ui::text(&app, "cache-total"),
            format!("Cached  {}", readings[2])
        );
        assert_eq!(
            ui::text(&app, "cache-purgeable"),
            format!("Purgeable  {}", readings[3])
        );
    }
}
