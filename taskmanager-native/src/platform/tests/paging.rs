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
        let pressure = snapshot.memory.pressure_pct;
        state.ingest(snapshot);
        app.layout(Size::new(1100., 700.));
        app.paint(&mut GfxCtx::new(&mut fb));
        if let Reading::Value(pct) = pressure {
            assert_eq!(
                ui::text(&app, "stat-RAM pressure"),
                format!("RAM pressure  {pct:.1}%")
            );
            assert!(find_widget_by_id(app.root(), "pressure-plot").is_some());
        }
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

#[cfg(target_os = "macos")]
#[test]
fn mac_ram_pressure_matches_sysctl_in_performance_and_settings() {
    use taskmanager_core::{
        build_app, install_theme_and_fonts, settings::Motion, AppState, SeriesId,
    };
    if std::env::var_os("TASKMANAGER_CHECK_RAM_PRESSURE").is_none() {
        return;
    }
    let reference = || {
        let result = Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.memorystatus_level"])
            .output()
            .unwrap();
        assert!(result.status.success());
        let free = std::str::from_utf8(&result.stdout)
            .unwrap()
            .trim()
            .parse::<u32>()
            .unwrap();
        100u32.checked_sub(free).unwrap()
    };
    let (mut provider, _) = native_platform();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    let mut matched = None;
    for generation in 1..=8 {
        let before = reference();
        let mut snapshot = Snapshot::new(Instant::now());
        snapshot.generation = generation;
        snapshot.memory = provider.sample_memory(&mut Vec::new());
        let after = reference();
        let measured = snapshot.memory.pressure_pct;
        state.ingest(snapshot.into());
        if before == after {
            assert_eq!(measured, Reading::Value(after as f32));
            matched = Some(format!("RAM pressure  {after}.0%"));
            break;
        }
        sleep(GAP);
    }
    let expected = matched.expect("no stable pressure reading");
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    state.show_performance(SeriesId::MemoryUsed);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    assert_eq!(ui::text(&app, "stat-RAM pressure"), expected);
    preview_memory(&state, &mut app, &mut fb, "settings-pressure-ram");
    assert_eq!(ui::text(&app, "settings-pressure-ram"), expected);
    eprintln!("Matched sysctl in both views: {expected}");
}

#[cfg(windows)]
#[test]
fn windows_live_memory_and_kernel_counters() {
    use taskmanager_core::telemetry::PageFaults;
    if std::env::var_os("TASKMANAGER_CHECK_PDH").is_none() {
        return;
    }
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let state = taskmanager_core::AppState::new();
    state.start_native(producer.machine_info());
    let first = producer.force_sample(Instant::now());
    assert!(matches!(
        first.cpu_demand,
        Some(taskmanager_core::telemetry::CpuDemand::Queued(
            Reading::Value(_)
        ))
    ));
    assert!(first.memory.page_faults.is_none());
    assert!(first.memory.page_ins.is_unavailable() && first.memory.page_outs.is_unavailable());
    sleep(std::time::Duration::from_secs(1));
    let second = producer.force_sample(Instant::now());
    let Some(PageFaults::CopyOnWrite([total, copies])) = second.memory.page_faults else {
        panic!("missing PDH page faults");
    };
    assert!(total.is_value() && copies.is_value());
    let ram = &second.memory;
    let commit = ram.committed.into_value().unwrap();
    assert!(ram.commit_limit.unwrap().into_value().unwrap() > 0);
    assert!(ram.commit_peak.unwrap().into_value().unwrap() >= commit);
    assert!(second.memory.page_ins.is_value() && second.memory.page_outs.is_value());
    if let Some(n) = topology::windows_total() {
        assert_eq!(second.cpu.per_cpu.len(), n);
        assert!(second.cpu.kernel_pct.is_value());
        for processor in &second.cpu.per_cpu {
            assert!(processor.kernel_pct.is_value());
        }
    }
    state.ingest(first);
    state.ingest(second.clone());
    verify_windows_views(state, &second);
}

// Drive the same widgets with deterministic samples locally and real PDH
// readings on Windows. Keep the measurements attached to their own tick.
fn verify_windows_views(state: taskmanager_core::AppState, second: &Snapshot) {
    use agg_gui::{widget::find_widget_by_id, Framebuffer, Key};
    use taskmanager_core::{
        build_app,
        format::{format_bytes, format_count, format_percent},
        install_theme_and_fonts,
        settings::Motion,
        telemetry::{CpuDemand, PageFaults},
        Page, SeriesId,
    };
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    state.edit_settings(|s| s.motion = Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    let ram = &second.memory;
    let bytes = [
        (
            "commit-used",
            "settings-committed",
            "Committed",
            ram.committed,
        ),
        (
            "commit-limit",
            "settings-commit-limit",
            "Commit limit",
            ram.commit_limit.unwrap(),
        ),
        (
            "commit-peak",
            "settings-commit-peak",
            "Peak commit",
            ram.commit_peak.unwrap(),
        ),
    ]
    .map(|(id, setting, title, value)| {
        (
            id,
            setting,
            format!("{title}  {}", format_bytes(value.into_value().unwrap())),
        )
    });
    let Some(PageFaults::CopyOnWrite([total, copies])) = ram.page_faults else {
        panic!("missing page faults")
    };
    let counts = [
        ("stat-Page ins", "In", ram.page_ins),
        ("stat-Page outs", "Out", ram.page_outs),
        ("stat-Faults", "Total", total),
        ("stat-COW", "COW", copies),
    ]
    .map(|(id, title, value)| {
        (
            id,
            format!("{title}  {}", format_count(value.into_value().unwrap())),
        )
    });
    for (id, _, value) in &bytes {
        assert_eq!(ui::text(&app, id), *value);
    }
    for (id, value) in &counts {
        assert_eq!(ui::text(&app, id), *value);
    }
    state.set_page(Page::Settings);
    ui::frame(&mut app, &mut fb);
    ui::click(&mut app, &mut fb, "jump-graphs");
    if let Reading::Value(kernel) = second.cpu.kernel_pct {
        assert_eq!(
            ui::text(&app, "settings-kernel"),
            format!("Kernel  {}", format_percent(kernel.into()))
        );
    }
    let Some(CpuDemand::Queued(Reading::Value(queue))) = second.cpu_demand else {
        panic!("missing processor queue")
    };
    let choose = |app: &mut agg_gui::App, fb: &mut Framebuffer, steps: usize| {
        ui::click(app, fb, "preview-device");
        for _ in 0..steps {
            app.on_key_down(Key::ArrowDown, Default::default());
        }
        app.on_key_down(Key::Enter, Default::default());
        ui::frame(app, fb);
    };
    let options = find_widget_by_id(app.root(), "preview-device")
        .unwrap()
        .properties()
        .into_iter()
        .find(|(name, _)| *name == "options")
        .unwrap()
        .1
        .parse::<usize>()
        .unwrap();
    choose(&mut app, &mut fb, options - 1);
    assert_eq!(
        ui::text(&app, "settings-demand"),
        format!("CPU queue  {}", format_count(queue.into()))
    );
    ui::click(&mut app, &mut fb, "preview-memory");
    choose(&mut app, &mut fb, 1);
    for (_, id, value) in bytes {
        assert_eq!(ui::text(&app, id), value);
    }
    for pair in counts.as_chunks::<2>().0 {
        choose(&mut app, &mut fb, 1);
        assert_eq!(ui::text(&app, "settings-page-first"), pair[0].1);
        assert_eq!(ui::text(&app, "settings-page-second"), pair[1].1);
    }
}

#[test]
fn windows_commit_and_paging_legends_match_across_views() {
    use taskmanager_core::{telemetry::CpuDemand, AppState, Reading::Value};
    let state = AppState::new();
    state.start_native(Default::default());
    let mut paging = super::super::paging::WindowsPaging::default();
    for i in 1..=2 {
        let mut s = Snapshot::new(Instant::now());
        s.generation = i;
        s.cpu.total_pct = Value(32.);
        s.cpu.kernel_pct = Value(7.25);
        s.cpu_demand = Some(CpuDemand::Queued(Value(2)));
        s.memory.total = Value(8 << 30);
        s.memory.used = Value(4 << 30);
        super::super::paging::windows_memory(
            &mut s.memory,
            4096,
            [1500000, 3000000, 2000000, 500000, 30000],
        );
        paging.fill(&mut s.memory, [17, 0, 16777217, 320].map(|n| Some(n * i)));
        let s = Arc::new(s);
        state.ingest(s.clone());
        if i == 2 {
            verify_windows_views(state.clone(), &s);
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
    fn reference() -> [u64; 7] {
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
        let [active, inactive, file, purgeable, anonymous, wired, compressed] = [
            "Pages active:",
            "Pages inactive:",
            "File-backed pages:",
            "Pages purgeable:",
            "Anonymous pages:",
            "Pages wired down:",
            "Pages occupied by compressor:",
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
        [
            active,
            inactive,
            file + purgeable,
            purgeable,
            anonymous.saturating_sub(purgeable),
            wired,
            compressed,
        ]
    }
    #[cfg(target_os = "linux")]
    fn reference() -> [u64; 4] {
        let text = std::fs::read_to_string("/proc/meminfo").unwrap();
        let bytes = |key: &str| {
            let field = text.lines().find_map(|s| s.strip_prefix(key)).unwrap();
            field
                .trim()
                .strip_suffix(" kB")
                .unwrap()
                .parse::<u64>()
                .unwrap()
                * 1024
        };
        [
            bytes("Active:"),
            bytes("Inactive:"),
            bytes("Active(anon):") + bytes("Inactive(anon):"),
            bytes("Active(file):") + bytes("Inactive(file):"),
        ]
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
        #[cfg(target_os = "linux")]
        let backing = snapshot.memory.list_backing.unwrap();
        let values = [
            lists.active,
            lists.inactive,
            #[cfg(target_os = "linux")]
            backing.anonymous,
            #[cfg(target_os = "linux")]
            backing.file_backed,
            #[cfg(target_os = "macos")]
            snapshot.memory.cached,
            #[cfg(target_os = "macos")]
            snapshot.memory.purgeable.unwrap(),
            #[cfg(target_os = "macos")]
            snapshot.memory.app,
            #[cfg(target_os = "macos")]
            snapshot.memory.wired,
            #[cfg(target_os = "macos")]
            snapshot.memory.compressed,
        ]
        .map(|v| v.into_value().unwrap());
        state.ingest(snapshot.into());
        eprintln!("Memory bytes (active, inactive, anonymous and file on Linux, plus cache, purgeable, app, wired and compressed on macOS): {before:?} / {values:?} / {after:?}");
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
    #[cfg(target_os = "linux")]
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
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

    #[cfg(target_os = "linux")]
    {
        let check = |app: &agg_gui::App, prefix: &str| {
            assert_eq!(
                ui::text(app, &format!("{prefix}list-anonymous")),
                format!("Anonymous  {}", readings[2])
            );
            assert_eq!(
                ui::text(app, &format!("{prefix}list-file")),
                format!("File-backed  {}", readings[3])
            );
        };
        check(&app, "");
        preview_memory(&state, &mut app, &mut fb, "settings-list-anonymous");
        check(&app, "settings-");
        eprintln!("Performance and Settings match active and inactive pages by type: {readings:?}");
    }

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
        for ((id, name), expected) in [
            ("composition-app", "App memory"),
            ("composition-wired", "Wired"),
            ("composition-compressed", "Compressed"),
        ]
        .into_iter()
        .zip(&readings[4..])
        {
            assert_eq!(ui::text(&app, id), format!("{name}  {expected}"));
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn tagged_pages_match_vm_stat_in_memory_and_settings() {
    use taskmanager_core::{
        build_app, format::format_bytes, install_theme_and_fonts, settings::Motion, AppState,
        SeriesId,
    };
    if std::env::var_os("TASKMANAGER_CHECK_TAGGED").is_none() {
        return;
    }
    fn reference() -> [u64; 2] {
        let output = Command::new("/usr/bin/vm_stat").output().unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        let page: u64 = text
            .split_once("page size of ")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        ["Pages tagged resident:", "Pages tagged compressed:"].map(|key| {
            let field = text
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .expect("requires memory tagging");
            field.trim().trim_end_matches('.').parse::<u64>().unwrap() * page
        })
    }
    let (mut provider, _) = native_platform();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    let mut expected = None;
    for generation in 1..=12 {
        let before = reference();
        let mut sample = Snapshot::new(Instant::now());
        sample.generation = generation;
        sample.memory = provider.sample_memory(&mut Vec::new());
        let after = reference();
        let tagged = sample.memory.tagged_pages.expect("missing tagged pages");
        let values = [tagged.resident, tagged.compressed].map(|v| v.into_value().unwrap());
        state.ingest(sample.into());
        eprintln!("Tagged bytes, resident and compressed: {before:?} / {values:?} / {after:?}");
        if before.map(format_bytes) == after.map(format_bytes)
            && values.map(format_bytes) == after.map(format_bytes)
        {
            expected = Some(after.map(format_bytes));
            break;
        }
        sleep(GAP);
    }
    let [resident, compressed] = expected.expect("no stable tagged readings");
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    state.show_performance(SeriesId::MemoryUsed);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    ui::frame(&mut app, &mut fb);
    let check = |app: &agg_gui::App, prefix: &str| {
        assert_eq!(
            ui::text(app, &format!("{prefix}tagged-resident")),
            format!("Resident  {resident}")
        );
        assert_eq!(
            ui::text(app, &format!("{prefix}tagged-compressed")),
            format!("Compressed  {compressed}")
        );
    };
    check(&app, "");
    preview_memory(&state, &mut app, &mut fb, "settings-tagged-resident");
    check(&app, "settings-");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn preview_memory(
    state: &taskmanager_core::AppState,
    app: &mut agg_gui::App,
    fb: &mut agg_gui::Framebuffer,
    target: &str,
) {
    state.set_page(taskmanager_core::Page::Settings);
    ui::frame(app, fb);
    ui::click(app, fb, "jump-graphs");
    ui::click(app, fb, "preview-memory");
    let options = agg_gui::widget::find_widget_by_id(app.root(), "preview-device")
        .unwrap()
        .properties()
        .into_iter()
        .find(|(key, _)| *key == "options")
        .unwrap()
        .1
        .parse::<usize>()
        .unwrap();
    for _ in 1..options {
        ui::click(app, fb, "preview-device");
        app.on_key_down(agg_gui::Key::ArrowDown, Default::default());
        app.on_key_down(agg_gui::Key::Enter, Default::default());
        ui::frame(app, fb);
        if agg_gui::widget::find_widget_by_id(app.root(), target).is_some() {
            break;
        }
    }
}
