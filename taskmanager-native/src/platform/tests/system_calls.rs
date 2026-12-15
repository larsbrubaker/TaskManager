//! Bracket the combined BSD/task sample with independent task-only reads,
//! then verify that Properties shows those exact lifetime totals.
use super::ui::{click, frame, text};
use super::*;
use taskmanager_core::{
    build_app, format::format_count, install_theme_and_fonts, settings::Motion, AppState,
};

fn own_counts() -> [u32; 4] {
    let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: the task-only flavor writes this exact SDK structure and the
    // buffer is only consumed after a successful full-size read.
    let info = unsafe {
        let n = libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        );
        assert_eq!(n, size);
        task.assume_init()
    };
    [
        info.pti_syscalls_unix,
        info.pti_syscalls_mach,
        info.pti_messages_sent,
        info.pti_messages_received,
    ]
    .map(|v| u32::try_from(v).unwrap())
}

#[test]
fn mac_system_call_counts_reach_properties() {
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let low = own_counts();
    let snapshot = producer.force_sample(Instant::now());
    let high = own_counts();
    let task = row(&snapshot, std::process::id()).unwrap();
    let measured = [
        task.unix_calls,
        task.mach_calls,
        task.messages_sent,
        task.messages_received,
    ]
    .map(|r| r.into_value().unwrap());
    eprintln!(
        "Unix calls, Mach calls, messages sent and received {low:?} <= {measured:?} <= {high:?}"
    );
    for i in 0..4 {
        assert!((low[i]..=high[i]).contains(&measured[i]));
    }
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.show_self = true;
    });
    state.ingest(snapshot);
    state.show_process(task.key);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    frame(&mut app, &mut fb);
    click(&mut app, &mut fb, "process-properties");
    click(&mut app, &mut fb, "property-unix-toggle");
    click(&mut app, &mut fb, "property-read-toggle");
    for (id, n) in [
        "property-unix-calls",
        "property-mach-calls",
        "property-messages-sent",
        "property-messages-received",
    ]
    .into_iter()
    .zip(measured)
    {
        assert_eq!(text(&app, id), format_count(u64::from(n)));
    }
    agg_gui::ui_thread::unbind_current_thread();
}
