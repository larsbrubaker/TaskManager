//! Check the displayed device block independently of filesystem allocation units.
use super::*;
use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
use taskmanager_core::{
    build_app, format::format_count, install_theme_and_fonts, AppState, SeriesId,
};

fn reference(id: &str) -> u32 {
    #[cfg(target_os = "macos")]
    let result = Command::new("diskutil")
        .args(["info", id])
        .output()
        .unwrap();
    #[cfg(target_os = "linux")]
    let result = Command::new("lsblk")
        .args(["-dnbo", "LOG-SEC", &format!("/dev/{id}")])
        .output()
        .unwrap();
    #[cfg(windows)]
    let result = {
        let index = id
            .strip_prefix("PhysicalDrive")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "(Get-CimInstance Win32_DiskDrive -Filter 'Index={index}').BytesPerSector"
                ),
            ])
            .output()
            .unwrap()
    };
    assert!(result.status.success(), "{result:?}");
    let text = String::from_utf8(result.stdout).unwrap();
    #[cfg(target_os = "macos")]
    let text = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Device Block Size:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    text.trim().parse().unwrap()
}

#[test]
fn live_disk_block_size() {
    if std::env::var_os("TASKMANAGER_CHECK_BLOCK_SIZE").is_none() {
        return;
    }
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let (provider, _) = native_platform();
    let mut producer = taskmanager_core::SampleProducer::new(Box::new(provider));
    let machine = producer.machine_info();
    let drive = machine.system_disk().expect("system drive");
    let bytes = reference(&drive.id);
    assert_eq!(drive.block_size(), Some(bytes));
    eprintln!("{} logical block {bytes} B", drive.id);
    let state = AppState::new();
    state.start_native(machine.clone());
    state.ingest(producer.force_sample(Instant::now()));
    state.show_performance(SeriesId::DiskRead(drive.id.clone()));
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    app.layout(Size::new(1100., 700.));
    app.paint(&mut GfxCtx::new(&mut fb));
    let label = find_widget_by_id(app.root(), "stat-Block size")
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<Label>()
        .unwrap();
    assert_eq!(
        label.text_str(),
        format!("{} B", format_count(bytes.into()))
    );
    assert_eq!(label.shown_text(), label.text_str());
}
