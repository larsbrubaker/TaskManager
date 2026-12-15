//! Exercise the production desktop against Xvfb or headless Weston and
//! a private tray watcher. Each backend runs in a fresh test process.
use super::*;
use agg_gui_shell::winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::WindowId,
};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};

struct DisplayCheck {
    x11: bool,
    ran: bool,
}

fn check_x11(
    window: &Window,
    state: &AppState,
    desktop: &mut Desktop,
    bus: &Connection,
    name: &str,
) {
    let id = match window.window_handle().unwrap().as_raw() {
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).unwrap(),
        RawWindowHandle::Xcb(h) => h.window.get(),
        _ => panic!("expected an X11 window"),
    };
    // A second client checks what the server actually received.
    let (x, _) = x11rb::connect(None).unwrap();
    let mapped = || {
        x.get_window_attributes(id)
            .unwrap()
            .reply()
            .unwrap()
            .map_state
    };
    let atom = x
        .intern_atom(false, b"_NET_WM_ICON")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    let icon = || {
        x.get_property(false, id, atom, AtomEnum::CARDINAL, 0, 1024 * 1024)
            .unwrap()
            .reply()
            .unwrap()
            .value32()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    };
    wait_until("initial map", || mapped() == MapState::VIEWABLE);
    wait_until("application icon", || icon().len() > 2);
    let original = icon();
    for mode in [
        MeterIcon::Cpu,
        MeterIcon::Memory,
        MeterIcon::Both,
        MeterIcon::Gpu,
        MeterIcon::CpuGpu,
        MeterIcon::GpuMemory,
        MeterIcon::All,
    ] {
        state.edit_settings(|p| p.live_icon = mode);
        assert!(!desktop.sync(state));
        let rgba = state.desktop_readings().pixels(mode, 64);
        let mut expected = vec![64, 64];
        expected.extend(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b])),
        );
        wait_until("meter pixels", || icon() == expected);
    }
    state.edit_settings(|p| p.live_icon = MeterIcon::Off);
    assert!(!desktop.sync(state));
    wait_until("original icon restored", || icon() == original);
    assert!(desktop.can_restore());
    assert!(!desktop.close(state));
    wait_until("hide on close", || mapped() == MapState::UNMAPPED);
    let item = Proxy::new(
        bus,
        name,
        "/StatusNotifierItem",
        "org.kde.StatusNotifierItem",
    )
    .unwrap();
    item.call::<_, _, ()>("Activate", &(0i32, 0i32)).unwrap();
    wait_until("restore by tray activation", || {
        assert!(!desktop.sync(state));
        mapped() == MapState::VIEWABLE
    });
    assert!(!desktop.close(state));
    wait_until("second hide", || mapped() == MapState::UNMAPPED);
    bus.release_name(WATCHER).unwrap();
    wait_until("restore after watcher loss", || {
        assert!(!desktop.sync(state));
        mapped() == MapState::VIEWABLE
    });
    assert!(!desktop.can_restore());
}

impl ApplicationHandler for DisplayCheck {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let (bus, registered, resume) = watcher();
        let window = Arc::new(events.create_window(Window::default_attributes()).unwrap());
        let state = AppState::new();
        state.enable_desktop(None);
        state.start_interactive_demo();
        state.edit_settings(|p| {
            p.tray = MeterIcon::All;
            p.hide_on_close = true;
        });
        let mut desktop = Desktop::new(window.clone());
        assert!(!desktop.sync(&state));
        let name = registered.recv_timeout(TIMEOUT).unwrap();
        assert!(!desktop.can_restore());
        resume.send(()).unwrap();
        wait_until("watcher accepted tray", || {
            desktop.tray.as_ref().unwrap().ready()
        });
        if self.x11 {
            check_x11(&window, &state, &mut desktop, &bus, &name);
        } else {
            assert!(matches!(
                window.window_handle().unwrap().as_raw(),
                RawWindowHandle::Wayland(_)
            ));
            assert!(!desktop.can_restore());
            assert!(!desktop.close(&state));
            assert!(!desktop.hidden);
            state.edit_settings(|p| p.live_icon = MeterIcon::All);
            assert!(!desktop.sync(&state));
            assert_eq!(
                state.settings_notice().as_deref(),
                Some("This desktop controls its own app icons")
            );
            state.edit_settings(|p| p.language = Language::Spanish);
            assert!(!desktop.sync(&state));
            assert_eq!(
                state.settings_notice().as_deref(),
                Some("El escritorio gestiona los iconos de las aplicaciones")
            );
            state.edit_settings(|p| p.live_icon = MeterIcon::Off);
            assert!(!desktop.sync(&state));
            assert_eq!(state.settings_notice(), None);
        }
        self.ran = true;
        events.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[test]
fn linux_window_tray_and_meter() {
    let Ok(backend) = std::env::var("TASKMANAGER_CHECK_WINDOW") else {
        return;
    };
    let mut builder = EventLoop::builder();
    match backend.as_str() {
        "x11" => {
            use agg_gui_shell::winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11().with_any_thread(true);
        }
        "wayland" => {
            use agg_gui_shell::winit::platform::wayland::EventLoopBuilderExtWayland;
            builder.with_wayland().with_any_thread(true);
        }
        _ => panic!("expected x11 or wayland"),
    }
    let mut check = DisplayCheck {
        x11: backend == "x11",
        ran: false,
    };
    builder.build().unwrap().run_app(&mut check).unwrap();
    assert!(check.ran);
}
