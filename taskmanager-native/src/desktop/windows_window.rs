//! Run in a fresh process because the event loop and menu handler are global.
//! Dispatch commands to our own tray window without moving the user's pointer.
use super::*;
use agg_gui_shell::winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowId,
};
use taskmanager_core::Page;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuItemID, GetMenuStringW, SendMessageW, MF_BYPOSITION, WM_COMMAND,
};

fn activate(desktop: &Desktop, title: &str) {
    let tray = desktop.tray.as_ref().unwrap();
    let menu = tray.menu_handle as _;
    // SAFETY: The tray icon owns the popup menu and its message window for
    // this entire call on the window thread. The buffer size is in WCHARs.
    unsafe {
        let count = GetMenuItemCount(menu);
        assert!(count > 0);
        for pos in 0..count {
            let mut label = [0u16; 128];
            let n = GetMenuStringW(
                menu,
                pos as u32,
                label.as_mut_ptr(),
                label.len() as i32,
                MF_BYPOSITION,
            );
            if String::from_utf16_lossy(&label[..n as usize]).trim_end() == title {
                let id = GetMenuItemID(menu, pos);
                assert_ne!(id, u32::MAX);
                SendMessageW(tray.icon.window_handle() as _, WM_COMMAND, id as usize, 0);
                return;
            }
        }
    }
    panic!("missing tray menu item {title}");
}

fn exercise(events: &ActiveEventLoop) {
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let window = Arc::new(
        events
            .create_window(Window::default_attributes().with_title("TaskManager tray check"))
            .unwrap(),
    );
    let state = AppState::new();
    state.enable_desktop(None);
    state.start_interactive_demo();
    state.set_page(Page::Performance);
    let mut desktop = Desktop::new(window.clone());
    assert!(!desktop.sync(&state));
    assert!(desktop.close(&state));

    state.edit_settings(|p| p.hide_on_close = true);
    assert!(!desktop.close(&state));
    assert_eq!(window.is_visible(), Some(true));
    assert_eq!(window.is_minimized(), Some(true));
    window.set_minimized(false);

    state.edit_settings(|p| p.tray = MeterIcon::All);
    assert!(!desktop.sync(&state));
    assert!(
        desktop.can_restore(),
        "notification area unavailable: {:?}",
        desktop.tray_error
    );
    for (title, page) in [
        ("Show TaskManager", Page::Performance),
        ("Settings…", Page::Settings),
        ("Resumen", Page::Summary),
    ] {
        if page == Page::Summary {
            state.edit_settings(|p| p.language = Language::Spanish);
            assert!(!desktop.sync(&state));
        }
        assert!(!desktop.close(&state));
        assert_eq!(window.is_visible(), Some(false));
        activate(&desktop, title);
        // Menu callbacks enqueue work. Only the next sync may restore the window.
        assert_eq!(window.is_visible(), Some(false));
        assert!(!desktop.sync(&state));
        assert_eq!(window.is_visible(), Some(true));
        assert_eq!(window.is_minimized(), Some(false));
        assert_eq!(state.page(), page);
        eprintln!("Windows tray restored {page:?} via {title}");
    }

    assert!(!desktop.close(&state));
    assert_eq!(window.is_visible(), Some(false));
    state.edit_settings(|p| p.tray = MeterIcon::Off);
    assert!(!desktop.sync(&state));
    assert_eq!(window.is_visible(), Some(true));

    state.edit_settings(|p| p.tray = MeterIcon::Cpu);
    assert!(!desktop.sync(&state));
    assert!(!desktop.close(&state));
    assert_eq!(window.is_visible(), Some(false));
    activate(&desktop, "Salir de TaskManager");
    assert!(desktop.sync(&state));
    assert_eq!(window.is_visible(), Some(false));
}

#[derive(Default)]
struct Check(Option<std::thread::Result<()>>);

impl ApplicationHandler for Check {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.0 = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || exercise(events),
        )));
        events.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[test]
fn windows_notification_area_restores_window() {
    if std::env::var("TASKMANAGER_CHECK_WINDOW").as_deref() != Ok("windows") {
        return;
    }
    let mut check = Check::default();
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut check)
        .unwrap();
    if let Err(error) = check.0.expect("event loop never resumed") {
        std::panic::resume_unwind(error);
    }
}
