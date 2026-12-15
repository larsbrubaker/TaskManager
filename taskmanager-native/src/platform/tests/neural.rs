//! Compare the native inventory with the Mac's own registry listing.
use super::*;
use taskmanager_core::{
    build_app, install_theme_and_fonts, settings::Motion, AppState, SampleProducer, SeriesId,
};

#[test]
fn live_neural_core_count_reaches_performance() {
    if std::env::var_os("TASKMANAGER_CHECK_ANE").is_none() {
        return;
    }
    let out = Command::new("/usr/sbin/ioreg")
        .args(["-r", "-n", "ane", "-l", "-w0"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut reference = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once("\"ANEDevicePropertyNumANECores\"="))
        .map(|(_, tail)| {
            tail.split([',', '}'])
                .next()
                .unwrap()
                .parse::<u32>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(
        !reference.is_empty(),
        "no ANE core property reported by ioreg"
    );
    reference.sort_unstable();
    let (provider, _) = native_platform();
    let mut producer = SampleProducer::new(Box::new(provider));
    let machine = producer.machine_info();
    assert_eq!(machine.npus.len(), reference.len());
    let state = AppState::new();
    state.start_native(machine.clone());
    state.edit_settings(|p| p.motion = Motion::Off);
    state.ingest(producer.force_sample(Instant::now()));
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    let mut displayed = Vec::new();
    for npu in &machine.npus {
        assert!(npu.blocks.is_unsupported());
        state.show_performance(SeriesId::NpuActive(npu.id.clone()));
        ui::frame(&mut app, &mut fb);
        if let Some(path) = std::env::var_os("TASKMANAGER_ANE_PREVIEW") {
            std::fs::write(
                path,
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
            )
            .unwrap();
        }
        displayed.push(
            ui::text(&app, "performance-value")
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<u32>()
                .unwrap(),
        );
    }
    displayed.sort_unstable();
    assert_eq!(displayed, reference);
    println!("Verified Neural Engine cores per device: {displayed:?}");
}
