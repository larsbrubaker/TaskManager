//! Follow live Windows operation counts and Linux system calls into Properties.
use super::ui::{click, frame, text};
use super::*;
use taskmanager_core::{
    build_app, format::format_count, install_theme_and_fonts, settings::Motion, AppState,
    SampleProducer,
};
#[cfg(windows)]
fn operations() -> [u64; 2] {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS,
    };
    let mut io = IO_COUNTERS::default();
    // SAFETY: the current process pseudo-handle is valid for the call and
    // the output points to an initialized, writable IO_COUNTERS.
    let ok = unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut io) };
    assert_ne!(ok, 0);
    [io.ReadOperationCount, io.WriteOperationCount]
}

#[cfg(target_os = "linux")]
fn operations() -> [u64; 2] {
    let data = std::fs::read_to_string("/proc/self/io").unwrap();
    ["syscr:", "syscw:"].map(|key| {
        data.lines()
            .find_map(|line| line.strip_prefix(key))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    })
}

#[test]
fn native_io_operations_reach_properties() {
    use std::io::{Read, Seek, Write};
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let mut file = tempfile::tempfile().unwrap();
    let initial = operations();
    file.write_all(b"process sample").unwrap();
    file.rewind().unwrap();
    file.read_exact(&mut [0; 14]).unwrap();
    let before = operations();
    let sample = producer.force_sample(Instant::now());
    let after = operations();
    let task = row(&sample, std::process::id()).unwrap();
    #[cfg(windows)]
    let counts = task.io_operations.unwrap();
    #[cfg(target_os = "linux")]
    let counts = task.io_syscalls.unwrap();
    for i in 0..2 {
        assert!(initial[i] < before[i]);
        assert!((before[i]..=after[i]).contains(&counts[i]));
    }

    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(producer.machine_info());
    state.edit_settings(|s| s.motion = Motion::Off);
    state.ingest(sample);
    state.show_process(task.key);
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    frame(&mut app, &mut fb);
    click(&mut app, &mut fb, "process-properties");
    click(&mut app, &mut fb, "property-read-toggle");
    assert_eq!(text(&app, "property-read-ops"), format_count(counts[0]));
    assert_eq!(text(&app, "property-write-ops"), format_count(counts[1]));
    agg_gui::ui_thread::unbind_current_thread();
}
