//! macOS status item and Windows notification area icon.
use super::*;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};
const SIZE: u32 = 44;
pub(super) fn listen(sender: Sender) {
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let command = match event.id.as_ref() {
            "tm-show" => Command::Show,
            "tm-summary" => Command::Summary,
            "tm-settings" => Command::Settings,
            "tm-quit" => Command::Quit,
            _ => return,
        };
        sender.send(command);
    }));
}
fn image(mode: MeterIcon, r: Readings) -> Result<Icon, String> {
    Icon::from_rgba(r.pixels(mode, SIZE), SIZE, SIZE).map_err(|e| e.to_string())
}
pub(super) struct Tray {
    icon: TrayIcon,
    #[cfg(all(test, windows))]
    menu_handle: isize,
    reading: MenuItem,
    actions: [MenuItem; 4],
    language: Language,
    #[cfg(windows)]
    pending: Option<(MeterIcon, Readings, Language)>,
}
impl Tray {
    pub(super) fn new(mode: MeterIcon, r: Readings, language: Language) -> Result<Self, String> {
        let menu = Menu::new();
        let reading = MenuItem::new(r.tooltip(mode, language), false, None);
        let ids = ["tm-show", "tm-summary", "tm-settings", "tm-quit"];
        let titles = menu_labels(language);
        let actions = std::array::from_fn(|i| MenuItem::with_id(ids[i], titles[i], true, None));
        let [show, summary, settings, quit] = &actions;
        menu.append_items(&[
            &reading,
            &PredefinedMenuItem::separator(),
            show,
            summary,
            settings,
            &PredefinedMenuItem::separator(),
            quit,
        ])
        .map_err(|e| format!("Tray menu unavailable · {e}"))?;
        #[cfg(all(test, windows))]
        let menu_handle = tray_icon::menu::ContextMenu::hpopupmenu(&menu);
        let icon = TrayIconBuilder::new()
            .with_icon(image(mode, r)?)
            .with_tooltip(r.tooltip(mode, language))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| format!("Tray unavailable · {e}"))?;
        Ok(Self {
            icon,
            #[cfg(all(test, windows))]
            menu_handle,
            reading,
            actions,
            language,
            #[cfg(windows)]
            pending: None,
        })
    }
    pub(super) fn update(
        &mut self,
        mode: MeterIcon,
        r: Readings,
        language: Language,
    ) -> Result<(), String> {
        if self.language != language {
            for (item, title) in self.actions.iter().zip(menu_labels(language)) {
                item.set_text(title);
                debug_assert_eq!(item.text(), title);
            }
            self.language = language;
        }
        let tip = r.tooltip(mode, language);
        self.reading.set_text(&tip);
        debug_assert_eq!(self.reading.text(), tip);
        let icon = image(mode, r)?;
        let result = self
            .icon
            .set_icon(Some(icon))
            .and_then(|_| self.icon.set_tooltip(Some(tip)))
            .map_err(|e| format!("Could not update tray · {e}"));
        #[cfg(windows)]
        {
            // Keep the listener alive for Explorer's TaskbarCreated message.
            // Only the newest meter needs replaying after re-registration.
            if result.is_err() && !self.ready() {
                self.pending = Some((mode, r, language));
                return Ok(());
            }
            self.pending = None;
        }
        result
    }
    #[cfg(target_os = "macos")]
    pub(super) fn status_item(&self) -> Option<objc2::rc::Retained<objc2_app_kit::NSStatusItem>> {
        self.icon.ns_status_item()
    }
    #[cfg(windows)]
    pub(super) fn ready(&self) -> bool {
        windows_tray_ready(self.icon.rect())
    }
    pub(super) fn failure(&mut self) -> Option<String> {
        #[cfg(windows)]
        if let Some((mode, r, language)) = self.pending {
            if self.ready() {
                return self.update(mode, r, language).err();
            }
        }
        None
    }
}

#[cfg(any(windows, test))]
fn windows_tray_ready(rect: Option<tray_icon::Rect>) -> bool {
    rect.is_some_and(|r| r.size.width > 0 && r.size.height > 0)
}

#[cfg(test)]
#[test]
fn windows_tray_requires_a_nonempty_shell_target() {
    assert!(!windows_tray_ready(None));
    for (width, height, expected) in [
        (0, 0, false),
        (16, 0, false),
        (0, 16, false),
        (16, 16, true),
    ] {
        let rect = tray_icon::Rect {
            position: (-80.0, 20.0).into(),
            size: (width, height).into(),
        };
        assert_eq!(windows_tray_ready(Some(rect)), expected);
    }
}

#[cfg(all(test, windows))]
#[test]
fn windows_tray_live_meter() {
    if std::env::var_os("TASKMANAGER_CHECK_WINDOWS_TRAY").is_none() {
        return;
    }
    let r = Readings::default();
    let mut tray = Tray::new(MeterIcon::Cpu, r, Language::English).unwrap();
    for mode in [MeterIcon::Memory, MeterIcon::All] {
        tray.update(mode, r, Language::Spanish).unwrap();
        assert!(tray.failure().is_none());
        assert_eq!(tray.reading.text(), r.tooltip(mode, Language::Spanish));
        if let Some((pending, _, _)) = tray.pending {
            assert_eq!(pending, mode);
        }
    }
    let ready = tray.ready();
    eprintln!("Windows tray target available: {ready}");
    if ready {
        // Replay even when the sample hasn't changed since Explorer returned.
        tray.pending = Some((MeterIcon::Cpu, r, Language::English));
        assert!(tray.failure().is_none());
        assert!(tray.pending.is_none());
        assert_eq!(
            tray.reading.text(),
            r.tooltip(MeterIcon::Cpu, Language::English)
        );
    } else {
        assert_eq!(closing(true, ready), Close::Minimize);
    }
}

#[cfg(all(test, windows))]
#[path = "windows_window.rs"]
mod windows_window;
