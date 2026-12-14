//! Opt-in desktop integration check. Launches a short-lived window and changes
//! only this process's icon, shortcut and menu. No settings file is loaded.
#[path = "../src/desktop/mod.rs"]
mod desktop;
use agg_gui_shell::winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};
use std::sync::Arc;
use taskmanager_core::{settings::MeterIcon, AppState};

struct Smoke;
impl ApplicationHandler for Smoke {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        agg_gui::ui_thread::mark_current_thread_as_ui_thread();
        let window = Arc::new(
            events
                .create_window(Window::default_attributes().with_title("TaskManager desktop check"))
                .expect("create window"),
        );
        let state = AppState::new();
        state.enable_desktop(None);
        state.start_interactive_demo();
        assert!(state.desktop_readings().gpu.is_some());
        let mut desktop = desktop::Desktop::new(window.clone());
        assert!(!desktop.sync(&state));
        assert!(desktop.close(&state));
        state.edit_settings(|p| {
            p.global_shortcut = true;
            p.live_icon = MeterIcon::Cpu;
            p.tray = MeterIcon::Both;
            p.hide_on_close = true;
        });
        assert!(!desktop.sync(&state));
        if let Some(message) = state.settings_notice() {
            eprintln!("Desktop integration reported {message}");
        }
        state.edit_settings(|p| {
            p.global_shortcut = false;
            p.tray = MeterIcon::Memory;
            p.live_icon = MeterIcon::Both;
        });
        assert!(!desktop.sync(&state));
        assert_eq!(state.settings_notice(), None);
        for (tray, dock) in [
            (MeterIcon::Gpu, MeterIcon::CpuGpu),
            (MeterIcon::GpuMemory, MeterIcon::Gpu),
            (MeterIcon::All, MeterIcon::All),
        ] {
            state.edit_settings(|p| {
                p.tray = tray;
                p.live_icon = dock;
            });
            assert!(!desktop.sync(&state));
            assert_eq!(state.settings_notice(), None);
        }
        // Change language without a fresh sample or a different meter.
        // Debug builds read the new titles back from the native menu items.
        #[cfg(not(target_os = "linux"))]
        for language in [
            taskmanager_core::language::Language::Spanish,
            taskmanager_core::language::Language::English,
        ] {
            state.edit_settings(|p| p.language = language);
            assert!(!desktop.sync(&state));
            assert_eq!(state.settings_notice(), None);
        }
        assert!(!desktop.close(&state));
        #[cfg(target_os = "macos")]
        assert_eq!(window.is_visible(), Some(false));
        state.edit_settings(|p| {
            p.live_icon = MeterIcon::Off;
            p.tray = MeterIcon::Off;
            p.hide_on_close = false;
        });
        assert!(!desktop.sync(&state));
        #[cfg(target_os = "macos")]
        assert_eq!(window.is_visible(), Some(true));
        assert!(desktop.close(&state));
        assert_eq!(state.settings_notice(), None);
        eprintln!("Window restored, desktop integrations released");
        events.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    EventLoop::new()?.run_app(&mut Smoke)?;
    Ok(())
}
