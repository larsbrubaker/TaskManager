//! Exercise Settings against a native window. By default, hidden software rendering keeps
//! the checks independent of GPU availability and display refresh timing.
#[cfg(any(windows, target_os = "macos"))]
#[path = "../src/desktop/mod.rs"]
mod desktop;
#[cfg(target_os = "macos")]
#[path = "window_settings/dock.rs"]
mod dock;
#[cfg(windows)]
#[path = "../src/platform/inventory/windows/icons/raster.rs"]
mod raster;
#[path = "../src/theme.rs"]
mod theme;
#[cfg(any(windows, target_os = "macos"))]
#[path = "window_settings/visible.rs"]
mod visible;
use agg_gui::{
    clock, ui_thread, widget::find_widget_screen_rect, App, Framebuffer, GfxCtx, Key, Modifiers,
    MouseButton, Size,
};
use agg_gui_shell::winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};
use std::{sync::Arc, time::Duration};
use taskmanager_core::{build_app, install_theme_and_fonts, AppState, Page, ThemeChoice};

const TITLE: &str = "TaskManager Settings check";

#[cfg(target_os = "macos")]
fn check_native(window: &Window, state: &AppState) {
    use agg_gui_shell::winit::window::Theme;
    use objc2_app_kit::{NSApplication, NSFloatingWindowLevel, NSNormalWindowLevel};
    let app = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let native = app
        .windows()
        .iter()
        .find(|w| w.title().to_string() == TITLE)
        .expect("Settings window");
    let expected = if state.settings().always_on_top {
        NSFloatingWindowLevel
    } else {
        NSNormalWindowLevel
    };
    assert_eq!(native.level(), expected, "AppKit level");
    assert_eq!(
        window.theme(),
        Some(if state.is_dark() {
            Theme::Dark
        } else {
            Theme::Light
        }),
        "native appearance for {:?}",
        state.theme()
    );
    eprintln!(
        "AppKit level {}, theme {:?}, choice {:?}",
        native.level(),
        window.theme(),
        state.theme()
    );
}

#[cfg(windows)]
fn check_native(window: &Window, state: &AppState) {
    use agg_gui_shell::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_TOPMOST,
    };
    let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
        panic!("expected Win32 window")
    };
    // SAFETY: the handle borrows our live window, and GWL_EXSTYLE only reads its style.
    let style = unsafe { GetWindowLongPtrW(handle.hwnd.get() as _, GWL_EXSTYLE) };
    assert_eq!(
        (style as u32 & WS_EX_TOPMOST) != 0,
        state.settings().always_on_top
    );
}

#[cfg(target_os = "linux")]
fn check_native(_: &Window, _: &AppState) {
    // The compositor may ignore level requests. Verify the UI state below.
}

fn frame(app: &mut App) -> Framebuffer {
    render(app, 1100, 700)
}

fn render(app: &mut App, width: u32, height: u32) -> Framebuffer {
    ui_thread::invoke_pending_actions();
    app.layout(Size::new(width.into(), height.into()));
    let mut fb = Framebuffer::new(width, height);
    app.paint(&mut GfxCtx::new(&mut fb));
    fb
}

fn save(name: &str, rgba: &[u8], width: u32, height: u32) {
    if let Some(dir) = std::env::var_os("TASKMANAGER_SETTINGS_PREVIEW") {
        std::fs::create_dir_all(&dir).unwrap();
        let png = agg_gui::screenshot::encode_png_rgba(rgba, width, height).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), png).unwrap();
    }
}

// Read the column colors from the rendered icon, independently of the
// source geometry. The dim track tint must survive downsampling even on
// the almost idle GPU in the demo. Ignore the neutral plate and margins.
#[cfg(any(test, windows, target_os = "macos"))]
fn check_channels(mode: taskmanager_core::settings::MeterIcon, side: usize, rgba: &[u8]) {
    use taskmanager_core::settings::MeterIcon::*;
    let expected = match mode {
        Cpu => "C",
        Gpu => "G",
        Memory => "M",
        Both => "CM",
        CpuGpu => "CG",
        GpuMemory => "GM",
        All => "CGM",
        Off => "",
    };
    let mut found = String::new();
    for x in 0..side {
        let channel = (0..side).find_map(|y| {
            let i = 4 * (y * side + x);
            let (r, g, b) = (rgba[i] as i16, rgba[i + 1] as i16, rgba[i + 2] as i16);
            if g - r.max(b) > 16 {
                Some('C')
            } else if b - g > 16 && g - r > 8 {
                Some('G')
            } else if r.min(b) - g > 16 {
                Some('M')
            } else {
                None
            }
        });
        if let Some(c) = channel {
            if !found.ends_with(c) {
                found.push(c);
            }
        }
    }
    assert_eq!(found, expected, "{mode:?} channels at {side}px");
}

#[test]
fn tiny_tracks_keep_their_distinct_channel_order() {
    use taskmanager_core::{settings::MeterIcon::*, ui::instruments::indicator::Readings};
    for load in [0, 4, 100] {
        let demo = Readings {
            cpu: Some(load),
            gpu: Some(load),
            memory: Some(load),
        };
        for side in [16, 20, 24, 32, 64] {
            for mode in [Cpu, Memory, Both, Gpu, CpuGpu, GpuMemory, All] {
                check_channels(mode, side as usize, &demo.pixels(mode, side));
            }
        }
    }
}

#[cfg(windows)]
fn verify_meter(window: &Window, state: &AppState, side: u32) -> Vec<u8> {
    let mode = state.settings().live_icon;
    let expected = state.desktop_readings().pixels(mode, side);
    let handle = icons(window).1;
    assert_ne!(handle, 0);
    let mut image = Vec::new();
    for background in [0, 255] {
        // SAFETY: WM_GETICON returned the window's current borrowed icon.
        // This thread keeps the window and icon unchanged until both draws finish.
        let mut pixels = unsafe { raster::draw(handle as _, side as i32, background) }.unwrap();
        for (i, (pixel, reference)) in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
        {
            pixel.swap(0, 2);
            pixel[3] = 255;
            // At smaller sizes Windows chooses the scaling filter.
            if side != 64 {
                continue;
            }
            // GDI can round antialiased edges differently. Compare the exact
            // opaque meter artwork and the fully transparent surround.
            match reference[3] {
                255 => assert_eq!(pixel, reference, "{mode:?} meter pixel {i}"),
                0 => assert_eq!(pixel[..3], [background; 3], "{mode:?} margin {i}"),
                _ => {}
            }
        }
        check_channels(mode, side as usize, &pixels);
        image.extend(pixels);
    }
    image
}

fn press(app: &mut App, id: &str) {
    let r = find_widget_screen_rect(app.root(), id).unwrap_or_else(|| panic!("missing {id}"));
    let x = r.x + r.width / 2.;
    let height = app.root().bounds().height;
    let y = height - (r.y + r.height / 2.);
    assert!(y > 0. && y < height, "{id} outside viewport: {r:?}");
    let scale = agg_gui::ux_scale::effective_scale();
    let (x, y) = (x * scale, y * scale);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
}

fn click(app: &mut App, id: &str) {
    press(app, id);
    let bounds = app.root().bounds();
    render(app, bounds.width as u32, bounds.height as u32);
}

#[cfg(windows)]
fn icons(window: &Window) -> (isize, isize) {
    use agg_gui_shell::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageW, ICON_BIG, ICON_SMALL, WM_GETICON,
    };
    let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
        panic!("expected Win32 window")
    };
    // SAFETY: our hidden window is live on this thread. WM_GETICON only reads
    // borrowed handles, which we compare without taking ownership.
    let read = |kind| unsafe { SendMessageW(handle.hwnd.get() as _, WM_GETICON, kind, 0) };
    (read(ICON_SMALL as usize), read(ICON_BIG as usize))
}

#[cfg(any(windows, target_os = "macos"))]
fn check_hint(app: &App, action: &str) {
    let hint = agg_gui::widget::find_widget_by_id(app.root(), "close-hint")
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<agg_gui::Label>())
        .unwrap()
        .text_str();
    assert!(hint.contains(action), "expected {action}, got {hint}");
}

#[cfg(target_os = "macos")]
fn check_status_item(desktop: &mut desktop::Desktop, app: &mut App, state: &AppState) {
    use taskmanager_core::settings::MeterIcon;
    let mut check = |action: &str| {
        assert!(!desktop.sync(state));
        frame(app);
        check_hint(app, action);
        desktop.status_item()
    };
    state.edit_settings(|p| p.tray = MeterIcon::All);
    let item = check("hides").unwrap();
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let button = item.button(mtm).unwrap();
    dock::check_menu_image(&button.image().unwrap(), MeterIcon::All);
    assert!(button.toolTip().unwrap().to_string().contains("Memory"));
    item.setVisible(false);
    // No change in readings or preferences. Exercise the periodic host check.
    std::thread::sleep(Duration::from_millis(1050));
    check("minimizes");
    item.setVisible(true);
    state.edit_settings(|p| p.tray = MeterIcon::Cpu);
    check("hides");
    let button = item.button(mtm).unwrap();
    dock::check_menu_image(&button.image().unwrap(), MeterIcon::Cpu);
    button.setEnabled(false);
    state.edit_settings(|p| p.tray = MeterIcon::Gpu);
    check("minimizes");
    button.setEnabled(true);
    state.edit_settings(|p| p.tray = MeterIcon::Memory);
    check("hides");
    eprintln!("Verified menu bar meters and hidden, disabled and restored close actions");
    state.edit_settings(|p| p.tray = MeterIcon::Off);
    assert!(check("minimizes").is_none());
}

fn check_meter_and_close(app: &mut App, window: &Arc<Window>, state: &AppState) {
    use taskmanager_core::settings::MeterIcon;
    #[cfg(target_os = "macos")]
    let original = dock::initial_icon(window);
    #[cfg(any(windows, target_os = "macos"))]
    let mut desktop = desktop::Desktop::new(window.clone());
    #[cfg(windows)]
    let original = {
        assert!(!desktop.sync(state));
        let (small, big) = icons(window);
        assert_ne!(big, 0, "missing application icon");
        assert_eq!(small, big);
        big
    };
    #[cfg(target_os = "linux")]
    let _ = window;

    click(app, "jump-desktop");
    clock::advance(Duration::from_millis(450));
    frame(app);
    #[cfg(windows)]
    let mut sheets = [16, 20, 24, 32, 64].map(|side| (side, Vec::new()));
    for (key, steps, expected) in [
        (Key::ArrowDown, 1, MeterIcon::Cpu),
        (Key::ArrowDown, 1, MeterIcon::Memory),
        (Key::ArrowDown, 1, MeterIcon::Both),
        (Key::ArrowDown, 1, MeterIcon::Gpu),
        (Key::ArrowDown, 1, MeterIcon::CpuGpu),
        (Key::ArrowDown, 1, MeterIcon::GpuMemory),
        (Key::ArrowDown, 1, MeterIcon::All),
        (Key::ArrowUp, 7, MeterIcon::Off),
    ] {
        click(app, "pref-live-icon");
        for _ in 0..steps {
            app.on_key_down(key.clone(), Modifiers::default());
        }
        app.on_key_down(Key::Enter, Modifiers::default());
        frame(app);
        assert_eq!(state.settings().live_icon, expected);
        #[cfg(target_os = "macos")]
        dock::verify(&mut desktop, state, &original);
        #[cfg(windows)]
        {
            let before = icons(window);
            assert!(!desktop.sync(state));
            let (small, big) = icons(window);
            assert_eq!(small, original);
            assert_ne!(big, 0);
            assert_ne!(big, before.1);
            assert_eq!(big == original, expected == MeterIcon::Off);
            assert!(!desktop.sync(state));
            assert_eq!(icons(window), (small, big));
            if expected != MeterIcon::Off {
                for (side, sheet) in &mut sheets {
                    sheet.push(verify_meter(window, state, *side));
                }
            }
            eprintln!("Verified Windows taskbar icon for {expected:?}");
        }
        if expected == MeterIcon::All {
            clock::advance(Duration::from_millis(400));
            save("Desktop", &frame(app).pixels_flipped(), 1100, 700);
            #[cfg(target_os = "macos")]
            dock::check_updates(&mut desktop, state, &original);
        }
    }
    #[cfg(windows)]
    for (side, sheet) in sheets {
        assert_eq!(sheet.len(), 7);
        let mut strip = Vec::new();
        let stride = side as usize * 4;
        for row in 0..2 * side as usize {
            for image in &sheet {
                strip.extend_from_slice(&image[row * stride..(row + 1) * stride]);
            }
        }
        let name = if side == 64 {
            "Meters".to_owned()
        } else {
            format!("Meters-{side}")
        };
        save(&name, &strip, 7 * side, 2 * side);
    }
    // Scrolled-out card borders once crossed the stationary Settings title.
    // Compare the whole header on this host, including intermediate frames.
    const HEADER_BYTES: usize = 54 * 1100 * 4;
    let before = frame(app).pixels_flipped();
    click(app, "jump-window");
    for step in 1..=27 {
        clock::advance(Duration::from_secs_f64(1. / 60.));
        let pixels = frame(app).pixels_flipped();
        assert!(
            pixels[..HEADER_BYTES] == before[..HEADER_BYTES],
            "Settings header changed during Window navigation at frame {step}"
        );
    }
    click(app, "pref-hide");
    assert!(state.settings().hide_on_close);
    clock::advance(Duration::from_millis(450));
    let after = frame(app).pixels_flipped();
    assert!(after[..HEADER_BYTES] == before[..HEADER_BYTES]);
    save("Window", &after, 1100, 700);
    #[cfg(target_os = "macos")]
    check_status_item(&mut desktop, app, state);
    click(app, "pref-quit");
    #[cfg(any(windows, target_os = "macos"))]
    assert!(desktop.sync(state));
    #[cfg(not(any(windows, target_os = "macos")))]
    assert!(state.take_quit_request());
    assert!(!state.take_quit_request());
    click(app, "pref-hide");
    assert!(!state.settings().hide_on_close);
    #[cfg(any(windows, target_os = "macos"))]
    assert!(desktop.close(state));
}

fn open_settings(app: &mut App) {
    // Exercise the desktop shortcut through the widget tree on this host.
    let mac = agg_gui::current_platform() == agg_gui::Platform::MacOS;
    let command = Modifiers {
        meta: mac,
        ctrl: !mac,
        ..Default::default()
    };
    app.on_key_down(Key::Char(','), command);
}

fn exercise(window: Arc<Window>) {
    ui_thread::mark_current_thread_as_ui_thread();
    let _time = clock::scoped_virtual(None);
    let fonts = install_theme_and_fonts(1.).unwrap();
    let state = AppState::new();
    state.enable_desktop(None);
    state.start_interactive_demo();
    state.set_page(Page::Performance);
    let mut theme = theme::WindowTheme::new(window.clone(), &state);
    theme.sync(&state);
    let mut app = build_app(&state, &fonts);
    frame(&mut app);
    open_settings(&mut app);
    frame(&mut app);
    assert_eq!(state.page(), Page::Settings);
    clock::advance(Duration::from_millis(300));
    frame(&mut app);
    let mut check = || {
        theme.sync(&state);
        assert_eq!(state.is_dark(), agg_gui::current_visuals().is_dark());
        check_native(&window, &state);
    };
    assert_eq!(state.theme(), ThemeChoice::System);
    for (key, steps, expected) in [
        (Key::ArrowDown, 1, ThemeChoice::Light),
        (Key::ArrowDown, 1, ThemeChoice::Dark),
        (Key::ArrowUp, 2, ThemeChoice::System),
    ] {
        click(&mut app, "pref-theme");
        for _ in 0..steps {
            app.on_key_down(key.clone(), Modifiers::default());
        }
        app.on_key_down(Key::Enter, Modifiers::default());
        frame(&mut app);
        assert_eq!(state.theme(), expected);
        check();
        if expected != ThemeChoice::System {
            save(
                &format!("{expected:?}"),
                &frame(&mut app).pixels_flipped(),
                1100,
                700,
            );
        }
    }
    check_meter_and_close(&mut app, &window, &state);
    for expected in [true, false] {
        click(&mut app, "pref-top");
        assert_eq!(state.settings().always_on_top, expected);
        check();
    }
    // Pin the opposite of the desktop so a missed update is observable.
    state.toggle_theme();
    check();
    let pinned = state.theme();
    state.set_theme(ThemeChoice::System);
    state.set_theme(pinned);
    check();
    state.set_theme(ThemeChoice::System);
    check();
    frame(&mut app);
    app.on_key_down(Key::Escape, Modifiers::default());
    frame(&mut app);
    assert_eq!(state.page(), Page::Performance);
    eprintln!("Settings shortcut and return to Performance passed");
    // Keep the compact preview independent of the host's actual tray.
    // Desktop::sync is never called with these simulated preferences.
    use taskmanager_core::{language::Language, settings::MeterIcon};
    state.edit_settings(|p| {
        p.language = Language::Spanish;
        p.live_icon = MeterIcon::All;
        p.tray = MeterIcon::CpuGpu;
    });
    state.open_settings();
    render(&mut app, 800, 600);
    click(&mut app, "jump-desktop");
    app.on_mouse_move(0., 0.);
    clock::advance(Duration::from_millis(500));
    let compact = render(&mut app, 800, 600);
    for id in ["pref-live-icon", "pref-tray"] {
        let hint = agg_gui::widget::find_widget_by_id(app.root(), &format!("{id}-hint"))
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(hint.shown_text(), hint.text_str());
        let menu = find_widget_screen_rect(app.root(), id).unwrap();
        let preview = find_widget_screen_rect(app.root(), &format!("{id}-preview")).unwrap();
        assert!(preview.x + preview.width <= menu.x && menu.x + menu.width <= 800.);
        assert!(preview.y >= 36. && preview.y + preview.height <= 546.);
    }
    save("Desktop-es", &compact.pixels_flipped(), 800, 600);
}

// Report a failed assertion after leaving the native event callback.
#[derive(Default)]
struct Check(Option<std::thread::Result<()>>);
impl ApplicationHandler for Check {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title(TITLE)
            .with_visible(false);
        let window = Arc::new(events.create_window(attrs).unwrap());
        self.0 = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || exercise(window),
        )));
        events.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::args().any(|arg| arg == "--visible") {
        return visible::run();
    }
    let mut check = Check::default();
    EventLoop::new()?.run_app(&mut check)?;
    if let Err(error) = check.0.expect("window did not open") {
        std::panic::resume_unwind(error);
    }
    Ok(())
}
