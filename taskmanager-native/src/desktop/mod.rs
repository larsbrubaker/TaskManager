//! Native status items live on the window thread. Event callbacks only enqueue
//! commands and wake the shell, never re-enter window or widget dispatch.
use agg_gui_shell::winit::window::Window;
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use std::sync::{mpsc, Arc};
use taskmanager_core::{
    language::Language,
    settings::{closing, CloseAction as Close, MeterIcon},
    ui::instruments::indicator::{menu_labels, Readings},
    AppState,
};
mod dock;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod tray;
#[cfg(not(target_os = "linux"))]
mod tray;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Show,
    Summary,
    Settings,
    Quit,
    Shortcut,
}

#[derive(Clone)]
struct Sender {
    tx: mpsc::Sender<Command>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Sender {
    fn send(&self, cmd: Command) {
        if self.tx.send(cmd).is_ok() {
            (self.wake)();
        }
    }
}
fn key() -> HotKey {
    HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Escape)
}

fn register() -> Result<GlobalHotKeyManager, String> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Err("Global shortcuts require an X11 desktop".into());
    }
    let manager =
        GlobalHotKeyManager::new().map_err(|e| format!("Global shortcuts unavailable · {e}"))?;
    manager
        .register(key())
        .map_err(|e| format!("Control + Shift + Escape unavailable · {e}"))?;
    Ok(manager)
}

// X11 clients can remap their window. Wayland clients cannot unminimize
// themselves. Both display variables can exist in the same session.
#[cfg(any(target_os = "linux", test))]
fn linux_can_hide(
    handle: Option<agg_gui_shell::winit::raw_window_handle::RawWindowHandle>,
) -> bool {
    use agg_gui_shell::winit::raw_window_handle::RawWindowHandle;
    matches!(
        handle,
        Some(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_))
    )
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Indicators {
    tray: (MeterIcon, Readings),
    dock: (MeterIcon, Readings),
    language: Language,
}

pub struct Desktop {
    window: Arc<Window>,
    rx: mpsc::Receiver<Command>,
    shortcut: Option<Result<GlobalHotKeyManager, String>>,
    tray: Option<tray::Tray>,
    tray_error: Option<String>,
    dock: dock::Dock,
    dock_error: Option<String>,
    last: Option<Indicators>,
    hidden: bool,
    last_restore_check: std::time::Instant,
}
impl Desktop {
    pub fn new(window: Arc<Window>) -> Self {
        let (tx, rx) = mpsc::channel();
        let queue = agg_gui::ui_thread::current_queue();
        let sender = Sender {
            tx,
            wake: Arc::new(move || {
                queue.signal_async_state_change();
            }),
        };
        tray::listen(sender.clone());
        let id = key().id();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id == id && event.state == HotKeyState::Pressed {
                sender.send(Command::Shortcut);
            }
        }));
        Self {
            window,
            rx,
            shortcut: None,
            tray: None,
            tray_error: None,
            dock: Default::default(),
            dock_error: None,
            last: None,
            hidden: false,
            last_restore_check: std::time::Instant::now(),
        }
    }
    fn show(&mut self) {
        if self.hidden {
            self.window.set_visible(true);
            self.hidden = false;
        }
        self.window.set_minimized(false);
        self.window.focus_window();
        self.window.request_redraw();
    }
    #[cfg(target_os = "macos")]
    pub fn status_item(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSStatusItem>> {
        self.tray.as_ref()?.status_item()
    }
    fn can_restore(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            use agg_gui_shell::winit::raw_window_handle::HasWindowHandle;
            if !linux_can_hide(self.window.window_handle().ok().map(|h| h.as_raw())) {
                return false;
            }
        }
        #[cfg(target_os = "macos")]
        {
            // The status item can outlive its place in the menu bar. An
            // auto-hidden menu bar still has an attached, usable button.
            self.status_item()
                .filter(|item| item.isVisible())
                .and_then(|item| item.button(objc2::MainThreadMarker::new()?))
                .is_some_and(|button| {
                    button.isEnabled() && !button.isHidden() && button.window().is_some()
                })
        }
        #[cfg(not(target_os = "macos"))]
        self.tray.as_ref().is_some_and(|t| t.ready())
    }
    pub fn close(&mut self, state: &AppState) -> bool {
        let can_restore = self.can_restore();
        state.set_tray_restorable(can_restore);
        match closing(state.settings().hide_on_close, can_restore) {
            Close::Exit => return true,
            Close::Hide => {
                self.hidden = true;
                self.window.set_visible(false);
            }
            Close::Minimize => self.window.set_minimized(true),
        }
        false
    }

    /// Returns true only on explicit Quit, which bypasses hide-on-close.
    pub fn sync(&mut self, state: &AppState) -> bool {
        if state.take_quit_request() {
            return true;
        }
        let prefs = state.settings();
        let mut changed = false;
        if prefs.global_shortcut != self.shortcut.is_some() {
            self.shortcut = prefs.global_shortcut.then(register);
            changed = true;
        }
        let live = state.desktop_readings();
        let next = Indicators {
            tray: (prefs.tray, live.selected(prefs.tray)),
            dock: (prefs.live_icon, live.selected(prefs.live_icon)),
            language: prefs.language,
        };
        if self.last != Some(next) {
            let previous = self.last.replace(next);
            let prior = previous.unwrap_or_default();
            if prior.tray.0 != prefs.tray {
                self.tray_error = None;
            }
            if prefs.tray == MeterIcon::Off {
                self.tray = None;
            } else if self.tray_error.is_none()
                && (prior.tray != next.tray || prior.language != next.language)
            {
                let result = match &mut self.tray {
                    Some(t) => t.update(prefs.tray, live, prefs.language),
                    None => tray::Tray::new(prefs.tray, live, prefs.language)
                        .map(|t| self.tray = Some(t)),
                };
                if let Err(e) = result {
                    self.tray_error = Some(e);
                    self.tray = None;
                }
            }
            let update_dock = previous.is_none() || prior.dock != next.dock;
            if update_dock {
                self.dock_error = self.dock.apply(&self.window, prefs.live_icon, live).err();
            }
            #[cfg(target_os = "macos")]
            if self.dock_error.is_none() && (update_dock || prior.language != next.language) {
                self.dock.describe(prefs.live_icon, live, prefs.language);
            }
            changed = true;
        }
        if let Some(e) = self.tray.as_mut().and_then(|t| t.failure()) {
            self.tray_error = Some(e);
            self.tray = None;
            changed = true;
        }
        // A tray host can appear or disappear without the readings changing.
        // Avoid querying the shell at animation frequency for a visible window.
        if changed
            || self.hidden
            || (self.tray.is_some() && self.last_restore_check.elapsed().as_secs() >= 1)
        {
            self.last_restore_check = std::time::Instant::now();
            let ready = self.can_restore();
            state.set_tray_restorable(ready);
            if self.hidden && !ready {
                self.show();
            }
        }
        if changed {
            let errors = [
                self.shortcut.as_ref().and_then(|s| s.as_ref().err()),
                self.tray_error.as_ref(),
                self.dock_error.as_ref(),
            ];
            state.set_desktop_notice(errors.into_iter().flatten().cloned());
        }
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                Command::Quit => return true,
                Command::Shortcut if !matches!(self.shortcut, Some(Ok(_))) => continue,
                Command::Summary => state.show_summary(),
                Command::Settings => state.show_settings(),
                _ => {}
            }
            self.show();
        }
        false
    }
}

#[cfg(test)]
#[test]
fn close_only_hides_with_a_working_return_path() {
    assert_eq!(closing(true, true), Close::Hide);
    assert_eq!(closing(true, false), Close::Minimize);
    assert_eq!(closing(false, true), Close::Exit);
    assert_eq!(closing(false, false), Close::Exit);
}

#[cfg(test)]
#[test]
fn linux_hide_requires_a_restorable_window_backend() {
    use agg_gui_shell::winit::raw_window_handle::{
        RawWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
    };
    assert!(linux_can_hide(Some(RawWindowHandle::Xlib(
        XlibWindowHandle::new(1)
    ))));
    assert!(linux_can_hide(Some(RawWindowHandle::Xcb(
        XcbWindowHandle::new(1.try_into().unwrap())
    ))));
    // Only the backend tag is inspected. Never pass this token to Wayland.
    let surface = WaylandWindowHandle::new(std::ptr::NonNull::dangling());
    assert!(!linux_can_hide(Some(RawWindowHandle::Wayland(surface))));
    assert!(!linux_can_hide(None));
}
