//! StatusNotifierItem for Linux. Run the blocking session-bus operations away
//! from the UI. If the desktop drops the watcher, surface the window again.
use super::*;
use ksni::blocking::TrayMethods;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};

static SENDER: OnceLock<Sender> = OnceLock::new();
pub(super) fn listen(sender: Sender) {
    let _ = SENDER.set(sender);
}
fn post(cmd: Command) {
    if let Some(sender) = SENDER.get() {
        sender.send(cmd);
    }
}

struct Item {
    icon: ksni::Icon,
    tip: String,
    language: Language,
    ready: Arc<AtomicBool>,
}
impl Item {
    fn icon(mode: MeterIcon, r: Readings) -> ksni::Icon {
        let mut data = r.pixels(mode, 32);
        for pixel in data.as_chunks_mut::<4>().0.iter_mut() {
            pixel.rotate_right(1);
        }
        ksni::Icon {
            width: 32,
            height: 32,
            data,
        }
    }
}
impl ksni::Tray for Item {
    fn id(&self) -> String {
        "taskmanager".into()
    }
    fn title(&self) -> String {
        self.tip.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.tip.clone(),
            ..Default::default()
        }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }
    fn activate(&mut self, _: i32, _: i32) {
        post(Command::Show);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |label: &str, cmd| {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |_: &mut Item| post(cmd)),
                ..Default::default()
            }
            .into()
        };
        let [show, summary, settings, quit] = menu_labels(self.language);
        vec![
            item(show, Command::Show),
            item(summary, Command::Summary),
            item(settings, Command::Settings),
            ksni::MenuItem::Separator,
            item(quit, Command::Quit),
        ]
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.ready.store(false, Ordering::Release);
        if let Some(sender) = SENDER.get() {
            (sender.wake)();
        }
        false
    }
}

type Update = (MeterIcon, Readings, Language);

pub(super) struct Tray {
    tx: mpsc::SyncSender<()>,
    pending: Arc<Mutex<Option<Update>>>,
    ready: Arc<AtomicBool>,
    errors: mpsc::Receiver<String>,
}
impl Tray {
    pub(super) fn new(mode: MeterIcon, r: Readings, language: Language) -> Result<Self, String> {
        let (tx, rx) = mpsc::sync_channel(1);
        let pending = Arc::new(Mutex::new(None::<Update>));
        let incoming = pending.clone();
        let (err, errors) = mpsc::channel();
        let ready = Arc::new(AtomicBool::new(false));
        let visible = ready.clone();
        std::thread::Builder::new()
            .name("taskmanager-tray".into())
            .spawn(move || {
                let run = || -> Result<(), String> {
                    let handle = Item {
                        icon: Item::icon(mode, r),
                        language,
                        tip: r.tooltip(mode, language),
                        ready: visible.clone(),
                    }
                    .spawn()
                    .map_err(|e| format!("Tray unavailable · {e}"))?;
                    visible.store(true, Ordering::Release);
                    loop {
                        if handle.is_closed() {
                            return Err("Desktop tray disconnected".into());
                        }
                        match rx.recv_timeout(std::time::Duration::from_millis(500)) {
                            Ok(()) => {
                                // Release the lock before rendering or calling D-Bus.
                                let latest =
                                    incoming.lock().map_err(|_| "Tray worker failed")?.take();
                                let Some((mode, r, language)) = latest else {
                                    continue;
                                };
                                let icon = Item::icon(mode, r);
                                handle
                                    .update(|item| {
                                        item.icon = icon;
                                        item.language = language;
                                        item.tip = r.tooltip(mode, language);
                                    })
                                    .ok_or("Desktop tray disconnected")?;
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => {
                                handle.shutdown().wait();
                                return Ok(());
                            }
                        }
                    }
                };
                if let Err(e) = run() {
                    visible.store(false, Ordering::Release);
                    let _ = err.send(e);
                    if let Some(sender) = SENDER.get() {
                        (sender.wake)();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx,
            pending,
            ready,
            errors,
        })
    }
    pub(super) fn update(
        &mut self,
        mode: MeterIcon,
        r: Readings,
        language: Language,
    ) -> Result<(), String> {
        // A busy desktop only needs the newest reading. A full channel
        // means the worker already has a wakeup for the pending value.
        *self.pending.lock().map_err(|_| "Tray worker failed")? = Some((mode, r, language));
        match self.tx.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => Err("Desktop tray disconnected".into()),
        }
    }
    pub(super) fn failure(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
    pub(super) fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire) && std::env::var_os("WAYLAND_DISPLAY").is_none()
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
