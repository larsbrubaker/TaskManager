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
    reading: MenuItem,
    actions: [MenuItem; 4],
    language: Language,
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
        let icon = TrayIconBuilder::new()
            .with_icon(image(mode, r)?)
            .with_tooltip(r.tooltip(mode, language))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| format!("Tray unavailable · {e}"))?;
        Ok(Self {
            icon,
            reading,
            actions,
            language,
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
        self.icon
            .set_icon(Some(image(mode, r)?))
            .and_then(|_| self.icon.set_tooltip(Some(tip)))
            .map_err(|e| format!("Could not update tray · {e}"))
    }
    pub(super) fn ready(&self) -> bool {
        true
    }
    pub(super) fn failure(&self) -> Option<String> {
        None
    }
}
