//! Check Linux process clock accounting against getrusage, then follow
//! the sampled identity and both counters into the Properties panel.
use super::ui::{click, frame, text};
use super::*;
use taskmanager_core::{
    build_app, install_theme_and_fonts, settings::Motion, AppState, SampleProducer,
};

#[test]
fn linux_process_times_reach_properties() {
    // SAFETY: sysconf reads a constant without pointers.
    let hz = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap();
    let tick = Duration::from_nanos(1_000_000_000u64.div_ceil(hz));
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let mut measure = || {
        let before = unix::own_cpu_split().unwrap();
        let snapshot = producer.force_sample(Instant::now());
        let after = unix::own_cpu_split().unwrap();
        let task = row(&snapshot, std::process::id()).unwrap();
        let times = task.cpu_split.unwrap();
        // stat truncates to ticks, getrusage truncates to microseconds.
        for (low, actual, high) in [
            (before.user, times.user, after.user),
            (before.kernel, times.kernel, after.kernel),
        ] {
            assert!(
                actual + tick >= low && actual < high + Duration::from_micros(1),
                "CLK_TCK={hz}, getrusage {low:?}..{high:?}, stat {actual:?}"
            );
        }
        assert_eq!(task.cpu_time, Reading::Value(times.user + times.kernel));
        eprintln!("CLK_TCK={hz} getrusage {before:?}..{after:?}, stat {times:?}");
        (snapshot, task.key, times)
    };

    let (first, key, start) = measure();
    // Exercise user time for several ticks even on an otherwise idle VM.
    let begin = Instant::now();
    while unix::own_cpu_split().unwrap().user < start.user + tick * 4 {
        assert!(begin.elapsed() < Duration::from_secs(10));
        let mut value = 19u64;
        for _ in 0..50_000 {
            value = std::hint::black_box(value.wrapping_mul(37));
        }
    }
    let (second, next_key, end) = measure();
    assert_eq!(key, next_key);
    assert!(end.user > start.user);
    assert!(end.kernel >= start.kernel);

    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(producer.machine_info());
    state.edit_settings(|s| s.motion = Motion::Off);
    state.ingest(first);
    state.show_process(key);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    frame(&mut app, &mut fb);
    click(&mut app, &mut fb, "process-properties");
    state.ingest(second);
    frame(&mut app, &mut fb);
    assert_eq!(state.selected_process(), Some(key));
    for (id, expected) in [
        ("property-user-time", end.user),
        ("property-kernel-time", end.kernel),
    ] {
        let widget = agg_gui::widget::find_widget_by_id(app.root(), id).unwrap();
        let exact = format!("{}.{:09} s", expected.as_secs(), expected.subsec_nanos());
        assert_eq!(widget.tooltip_text(), Some(exact.as_str()));
        eprintln!("{id} {} ({exact})", text(&app, id));
    }
    agg_gui::ui_thread::unbind_current_thread();
}
