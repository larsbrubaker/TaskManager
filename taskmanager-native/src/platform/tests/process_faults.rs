//! Compare process activity rates with native counters over a measured interval.
use super::*;

#[test]
fn process_fault_rate_matches_the_live_counter_and_measured_interval() {
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let pid = std::process::id();
    #[cfg(target_os = "linux")]
    let before = own_fault_subset();
    #[cfg(target_os = "macos")]
    let (before, pages_before) = own_fault_events();
    #[cfg(target_os = "macos")]
    let idle_before = own_idle_wakeups();
    let first = producer.force_sample(Instant::now());
    sleep(GAP);
    let second = producer.force_sample(Instant::now());
    #[cfg(target_os = "linux")]
    let after = own_fault_subset();
    #[cfg(target_os = "macos")]
    let (after, pages_after) = own_fault_events();
    let elapsed = second.taken_at.duration_since(first.taken_at);
    let a = row(&first, pid).expect("first test process sample");
    let b = row(&second, pid).expect("second test process sample");
    assert_eq!(a.key, b.key);
    assert!(a.faults_per_sec.is_unavailable());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use taskmanager_core::process::FaultKind;
        let start = a.fault_detail.unwrap();
        let end = b.fault_detail.unwrap();
        assert_eq!(start.kind, end.kind);
        #[cfg(target_os = "macos")]
        assert_eq!(end.kind, FaultKind::CopyOnWrite);
        assert!(before <= start.total && end.total <= after);
        #[cfg(target_os = "linux")]
        assert_eq!(end.kind, FaultKind::Major);
        assert_eq!(start.per_sec, None);
        assert_eq!(
            end.per_sec,
            Some((end.total - start.total) as f64 / elapsed.as_secs_f64())
        );
    }
    #[cfg(target_os = "macos")]
    {
        let start = a.page_ins.into_value().unwrap();
        let end = b.page_ins.into_value().unwrap();
        assert!(pages_before <= start && end <= pages_after);
        assert!(a.page_ins_per_sec.is_unavailable());
        assert_eq!(
            b.page_ins_per_sec,
            Reading::Value((end - start) as f64 / elapsed.as_secs_f64())
        );
        assert!(a.switches_per_sec.is_unavailable());
        let switches =
            b.context_switches.into_value().unwrap() - a.context_switches.into_value().unwrap();
        assert!(switches > 0, "the test task slept between samples");
        assert_eq!(
            b.switches_per_sec,
            Reading::Value(switches as f64 / elapsed.as_secs_f64())
        );
        let idle_start = a.idle_wakeups.into_value().unwrap();
        let idle_end = b.idle_wakeups.into_value().unwrap();
        assert!(idle_before <= idle_start && idle_end <= own_idle_wakeups());
        assert!(a.idle_wakeups_per_sec.is_unavailable());
        assert_eq!(
            b.idle_wakeups_per_sec,
            Reading::Value((idle_end - idle_start) as f64 / elapsed.as_secs_f64())
        );
        assert!(a.wakeups_per_sec.is_unavailable());
        let count =
            b.interrupt_wakeups.into_value().unwrap() - a.interrupt_wakeups.into_value().unwrap();
        assert_eq!(
            b.wakeups_per_sec,
            Reading::Value(count as f64 / elapsed.as_secs_f64())
        );
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    verify_ranking(first, second);
    let delta = b.page_faults.into_value().unwrap() - a.page_faults.into_value().unwrap();
    assert_eq!(
        b.faults_per_sec,
        Reading::Value(delta as f64 / elapsed.as_secs_f64())
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn verify_ranking(first: std::sync::Arc<Snapshot>, second: std::sync::Arc<Snapshot>) {
    use super::ui::{click, frame, text};
    use taskmanager_core::{build_app, install_theme_and_fonts, settings::Motion, AppState, Page};
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    state.set_page(Page::Processes);
    state.ingest(first);
    state.ingest(second.clone());
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    frame(&mut app, &mut fb);
    click(&mut app, &mut fb, "rank-switch");
    click(&mut app, &mut fb, "rank-subset");
    let pid = text(&app, "rank-subset-pid-0");
    let top = row(&second, pid.strip_prefix("PID ").unwrap().parse().unwrap()).unwrap();
    let rate = top.fault_detail.unwrap().per_sec.unwrap();
    let shown = text(&app, "rank-subset-value-0");
    let expected = if rate > 0. && rate < 0.05 {
        "<0.1".to_string()
    } else {
        format!("{rate:.1}")
    };
    assert_eq!(shown, expected);
    click(&mut app, &mut fb, "rank-subset-0");
    assert_eq!(state.selected_process(), Some(top.key));
    click(&mut app, &mut fb, "process-properties");
    assert_eq!(text(&app, "property-fault-rate"), shown);
    #[cfg(target_os = "macos")]
    {
        click(&mut app, &mut fb, "process-search");
        app.on_text_input(" ");
        frame(&mut app, &mut fb);
        click(&mut app, &mut fb, "rank-context-toggle");
        let pid = text(&app, "rank-switches-pid-0");
        let top = row(&second, pid.strip_prefix("PID ").unwrap().parse().unwrap()).unwrap();
        let rate = top.switches_per_sec.into_value().unwrap();
        assert!(rate > 0.);
        assert_eq!(text(&app, "rank-switches-value-0"), format!("{rate:.1}"));
        click(&mut app, &mut fb, "rank-switches-0");
        assert_eq!(state.selected_process(), Some(top.key));
        click(&mut app, &mut fb, "process-properties");
        assert_eq!(text(&app, "property-switch-rate"), format!("{rate:.1}"));
        click(&mut app, &mut fb, "property-page-ins-toggle");
        let pages = top.page_ins_per_sec.into_value().unwrap();
        let expected = if pages > 0. && pages < 0.05 {
            "<0.1".to_string()
        } else {
            format!("{pages:.1}")
        };
        assert_eq!(text(&app, "property-page-in-rate"), expected);
        state.show_performance(taskmanager_core::SeriesId::SystemPower);
        frame(&mut app, &mut fb);
        click(&mut app, &mut fb, "energy-switch");
        click(&mut app, &mut fb, "energy-idle");
        let pid = text(&app, "energy-pid-0");
        let top = row(&second, pid.strip_prefix("PID ").unwrap().parse().unwrap()).unwrap();
        let rate = top.idle_wakeups_per_sec.into_value().unwrap();
        let shown = text(&app, "energy-score-0");
        assert_eq!(
            shown,
            if rate > 0. && rate < 0.05 {
                "<0.1".to_string()
            } else {
                format!("{rate:.1}")
            }
        );
        click(&mut app, &mut fb, "energy-process-0");
        assert_eq!(state.selected_process(), Some(top.key));
        click(&mut app, &mut fb, "process-properties");
        assert_eq!(text(&app, "property-idle-wakeups"), shown);
    }
}

#[cfg(target_os = "linux")]
fn own_fault_subset() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage fills this properly aligned struct on success.
    unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        u64::try_from(usage.assume_init().ru_majflt).unwrap()
    }
}

/// Bracket the provider's BSD task query with independent Mach readings
/// from the test process itself. No access to another task is required.
#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn own_fault_events() -> (u64, u64) {
    const TASK_EVENTS_INFO: u32 = 2;
    // mach/task_info.h defines eight integer_t fields, pageins second and cow_faults third.
    let mut info = [0_i32; 8];
    let mut count = info.len() as u32;
    // SAFETY: the buffer is aligned, sized in Mach integers and used only
    // after the kernel confirms success and the complete field count.
    let result = unsafe {
        libc::task_info(
            libc::mach_task_self(),
            TASK_EVENTS_INFO,
            info.as_mut_ptr(),
            &mut count,
        )
    };
    assert_eq!(result, libc::KERN_SUCCESS);
    assert_eq!(count, 8);
    (
        u64::try_from(info[2]).unwrap(),
        u64::try_from(info[1]).unwrap(),
    )
}

#[cfg(target_os = "macos")]
fn own_idle_wakeups() -> u64 {
    // V2 exposes the same counter independently of the sampler's V4 buffer.
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: the buffer matches the requested version and is read only on success.
    unsafe {
        assert_eq!(
            libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V2,
                usage.as_mut_ptr().cast()
            ),
            0
        );
        usage.assume_init().ri_pkg_idle_wkups
    }
}

/// Compare the sampled process with an independent status read around the
/// same tick. The sleeping child has finished loading its executable.
#[cfg(target_os = "linux")]
#[test]
fn live_process_memory_components_match_proc_status() {
    let (mut provider, _) = native_platform();
    let mut child = spawn_sleeper();
    let pid = child.id();
    sleep(GAP);
    let status = || std::fs::read_to_string(format!("/proc/{pid}/status"));
    let before = status();
    let observed = row(&sample(&mut provider), pid);
    let after = status();
    child.kill().unwrap();
    child.wait().unwrap();
    let (before, after) = (before.unwrap(), after.unwrap());
    let memory = observed
        .unwrap()
        .memory_detail
        .expect("sleeping child memory");
    for (name, value) in [
        ("RssAnon:", memory.anonymous),
        ("RssFile:", memory.file),
        ("RssShmem:", memory.shared),
        ("VmSwap:", memory.swap),
    ] {
        let bytes = |status: &str| {
            status
                .lines()
                .find(|line| line.starts_with(name))
                .and_then(|line| line.split_ascii_whitespace().nth(1))
                .map(|n| n.parse::<u64>().unwrap() * 1024)
        };
        let (a, b) = (bytes(&before), bytes(&after));
        assert!(
            (a.min(b)..=a.max(b)).contains(&value),
            "{name} {a:?} -> {value:?} -> {b:?}"
        );
    }
}
