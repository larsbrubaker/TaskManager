//! Drive a visible demo through the reactive shell. No virtual time, saved
//! preferences, system-wide input or global shortcut registration.
use super::*;
use agg_gui_shell::{RedrawPolicy, ShellConfig, ShellControl, ShellError, ShellHost};
use std::{cell::Cell, rc::Rc, sync::mpsc, time::Instant};
use taskmanager_core::{
    platform::demo::{demo_platform, DEFAULT_DEMO_SEED},
    settings::MeterIcon,
    ui::instruments::indicator::Readings,
    SampleProducer, Snapshot,
};

/// Follow the native sampler's bounded delivery and UI wakeup path. The
/// provider is seeded and never queries personal process or device data.
fn sample_on_worker(state: &AppState) -> std::io::Result<mpsc::Receiver<Arc<Snapshot>>> {
    let (provider, services) = demo_platform(DEFAULT_DEMO_SEED);
    let mut producer = SampleProducer::new(Box::new(provider));
    producer.set_interval(state.settings().interval.duration());
    state.set_services(Arc::new(services));
    state.start_native(producer.machine_info());
    state.ingest(producer.force_sample(Instant::now()));
    let queue = ui_thread::current_queue();
    let (send, receive) = mpsc::sync_channel(2);
    std::thread::Builder::new()
        .name("settings-demo-sampler".into())
        .spawn(move || loop {
            std::thread::sleep(producer.due_in(Instant::now()));
            if let Some(sample) = producer.tick(Instant::now()) {
                if send.send(sample).is_err() {
                    break;
                }
                queue.signal_async_state_change();
            }
        })?;
    Ok(receive)
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let done = Rc::new(Cell::new(false));
    let completed = done.clone();
    let config = ShellConfig::new(TITLE)
        .with_logical_size(1100., 700.)
        // Hosted Windows runners use the DX12 software adapter.
        .with_force_fallback_adapter(cfg!(windows) && std::env::args().any(|arg| arg == "--warp"))
        .with_redraw_policy(RedrawPolicy::Reactive)
        .with_device_label("Task Manager visible Settings check");
    agg_gui_shell::run(config, move |init| {
        let window = init.window().clone();
        let fonts = install_theme_and_fonts(init.device_scale())
            .map_err(ShellError::app)?
            .with_shared_text_cache();
        let state = AppState::new();
        state.enable_desktop(None);
        let samples = sample_on_worker(&state).map_err(ShellError::app)?;
        state.set_page(Page::Performance);
        let mut theme = theme::WindowTheme::new(window.clone(), &state);
        theme.sync(&state);
        let app = build_app(&state, &fonts);
        #[cfg(target_os = "macos")]
        let original = dock::initial_icon(&window);
        let mut desktop = desktop::Desktop::new(window.clone());
        assert!(!desktop.sync(&state));
        #[cfg(windows)]
        let original = icons(&window).0;
        let now = Instant::now();
        ui_thread::run_on_idle_after(Duration::from_secs(45), || {});
        Ok((
            app,
            Live {
                window,
                state,
                samples,
                painted: false,
                theme,
                desktop,
                original,
                completed,
                stage: Stage::Open,
                ready: now,
                started: now,
            },
        ))
    })?;
    eprintln!("Visible Settings shell returned");
    assert!(done.get(), "shell exited before Settings Quit");
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Stage {
    Open,
    Desktop,
    Meter,
    Tray,
    Window,
    Pin,
    Unpin,
    Hide,
    Close,
    Pending,
    Hidden(Readings, Instant),
    Restored,
    Disable,
    Return,
    Quit,
    Exiting,
}

struct Live {
    window: Arc<Window>,
    state: AppState,
    samples: mpsc::Receiver<Arc<Snapshot>>,
    painted: bool,
    theme: theme::WindowTheme,
    desktop: desktop::Desktop,
    #[cfg(target_os = "macos")]
    original: dock::Original,
    #[cfg(windows)]
    original: isize,
    completed: Rc<Cell<bool>>,
    stage: Stage,
    ready: Instant,
    started: Instant,
}

fn select(app: &mut App, id: &str, key: Key, count: usize) {
    press(app, id);
    for _ in 0..count {
        app.on_key_down(key.clone(), Modifiers::default());
    }
    app.on_key_down(Key::Enter, Modifiers::default());
}

impl Live {
    fn verify_icon(&mut self) {
        assert_eq!(self.state.settings_notice(), None);
        #[cfg(target_os = "macos")]
        dock::verify(&mut self.desktop, &self.state, &self.original);
        #[cfg(windows)]
        {
            let (small, big) = icons(&self.window);
            assert_ne!(small, 0);
            assert_eq!(small, self.original);
            if self.state.settings().live_icon == MeterIcon::Off {
                assert_eq!(big, small);
            } else {
                assert_ne!(big, small);
                verify_meter(&self.window, &self.state, 64);
            }
        }
    }

    fn close_window(&self) {
        #[cfg(target_os = "macos")]
        objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap())
            .windows()
            .iter()
            .find(|w| w.title().to_string() == TITLE)
            .unwrap()
            .performClose(None);
        #[cfg(windows)]
        {
            use agg_gui_shell::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
            let RawWindowHandle::Win32(handle) = self.window.window_handle().unwrap().as_raw()
            else {
                panic!("expected Win32 window")
            };
            // SAFETY: this is our own live HWND. WM_CLOSE carries no pointers.
            assert_ne!(
                unsafe { PostMessageW(handle.hwnd.get() as _, WM_CLOSE, 0, 0) },
                0
            );
        }
    }

    fn advance(&mut self, stage: Stage) {
        eprintln!("Visible Settings: {stage:?}");
        self.stage = stage;
        self.painted = false;
        let delay = Duration::from_millis(500);
        self.ready = Instant::now() + delay;
        agg_gui::animation::request_layout();
        ui_thread::run_on_idle_after(delay, agg_gui::animation::request_draw);
    }
}

impl ShellHost for Live {
    // RedrawRequested can paint outside the idle pass, especially on
    // Windows. Observe both paint paths before driving the next control.
    fn on_frame(&mut self, _: &mut App, _: &agg_gui_shell::Frame) {
        self.painted = Instant::now() >= self.ready;
    }

    fn on_close_requested(&mut self, _: &mut App) -> bool {
        assert!(matches!(self.stage, Stage::Pending));
        assert!(!self.desktop.close(&self.state));
        assert_eq!(self.window.is_visible(), Some(false));
        eprintln!("Visible Settings received native close and hid the window");
        self.stage = Stage::Hidden(self.state.desktop_readings(), Instant::now());
        false
    }

    fn on_exit(&mut self, _: &mut App) {
        assert!(matches!(self.stage, Stage::Exiting));
        self.completed.set(true);
        eprintln!("Visible Settings reached shell shutdown");
    }

    fn on_idle(&mut self, app: &mut App, control: &mut ShellControl<'_>) {
        use Stage::*;
        assert!(
            self.started.elapsed().as_secs() < 45,
            "stalled at {:?}",
            self.stage
        );
        let mut latest = None;
        for sample in self.samples.try_iter() {
            latest = Some(sample.taken_at);
            self.state.ingest(sample);
        }
        self.theme.sync(&self.state);
        assert!(!self.desktop.sync(&self.state), "unexpected Quit");
        // A hidden window need not paint. Wait for the next real demo sample.
        if let Hidden(before, hidden_at) = self.stage {
            if latest.is_none_or(|at| at <= hidden_at) || self.state.desktop_readings() == before {
                return;
            }
            assert_eq!(self.window.is_visible(), Some(false));
            self.verify_icon();
            eprintln!("Verified a fresh meter reading while hidden");
            self.state.edit_settings(|p| p.tray = MeterIcon::Off);
            assert!(!self.desktop.sync(&self.state));
            self.advance(Restored);
            return;
        }
        if !self.painted {
            return;
        }
        let next = match self.stage {
            Open => {
                open_settings(app);
                Desktop
            }
            Desktop => {
                assert_eq!(self.state.page(), Page::Settings);
                press(app, "jump-desktop");
                Meter
            }
            Meter => {
                select(app, "pref-live-icon", Key::ArrowDown, 7);
                Tray
            }
            Tray => {
                assert_eq!(self.state.settings().live_icon, MeterIcon::All);
                select(app, "pref-tray", Key::ArrowDown, 1);
                Window
            }
            Window => {
                assert_eq!(self.state.settings().tray, MeterIcon::Cpu);
                press(app, "jump-window");
                Pin
            }
            Pin => {
                press(app, "pref-top");
                Unpin
            }
            Unpin => {
                assert!(self.state.settings().always_on_top);
                check_native(&self.window, &self.state);
                press(app, "pref-top");
                Hide
            }
            Hide => {
                assert!(!self.state.settings().always_on_top);
                check_native(&self.window, &self.state);
                press(app, "pref-hide");
                Close
            }
            Close => {
                assert!(self.state.settings().hide_on_close);
                self.verify_icon();
                check_hint(app, "hides");
                eprintln!("Visible Settings sending native close");
                self.stage = Pending;
                self.close_window();
                return;
            }
            Restored => {
                assert_eq!(self.window.is_visible(), Some(true));
                assert_ne!(self.window.is_minimized(), Some(true));
                check_hint(app, "minimizes");
                press(app, "jump-desktop");
                Disable
            }
            Disable => {
                select(app, "pref-live-icon", Key::ArrowUp, 7);
                Return
            }
            Return => {
                assert_eq!(self.state.settings().live_icon, MeterIcon::Off);
                self.verify_icon();
                press(app, "jump-window");
                Quit
            }
            Quit => {
                press(app, "pref-quit");
                // Consume Quit in this idle pass. A real input event has
                // already run before the host synchronizes the desktop.
                assert!(self.desktop.sync(&self.state), "Quit was not delivered");
                self.stage = Exiting;
                control.request_exit();
                eprintln!("Visible Settings requested shell exit");
                return;
            }
            Pending | Hidden(..) | Exiting => return,
        };
        self.advance(next);
    }
}
