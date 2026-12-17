//! Apply preferences synchronously and persist only deliberate edits.
//! Loading a profile or supplying a launch override never writes to storage.
use super::*;
use crate::settings::{Motion, Settings, SettingsStore};
#[derive(Default)]
pub(super) struct Preferences {
    current: Cell<Settings>,
    system_motion: Cell<Motion>,
    store: RefCell<Option<Box<dyn SettingsStore>>>,
    notice: RefCell<Option<(&'static str, String)>>,
    desktop_notice: RefCell<Vec<String>>,
    version: Cell<u64>,
    pid: Cell<Option<crate::Pid>>,
    locations: RefCell<[SettingsLocation; 2]>,
    pinned_page: Cell<Option<Page>>,
    pinned_theme: Cell<Option<crate::ThemeChoice>>,
    desktop: Cell<bool>,
    tray_restorable: Cell<bool>,
    shortcut: RefCell<Option<Result<(), String>>>,
    shortcut_changed: Cell<u64>,
    shortcut_at: Cell<Option<web_time::Instant>>,
    quit_requested: Cell<bool>,
    window: Rc<Cell<bool>>,
    window_change: Cell<Option<(bool, web_time::Instant)>>,
    title: Rc<RefCell<String>>,
}

/// Each layout has its own navigation history. Persist semantic choices
/// because localized labels, section counts and menu indices can all change.
#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct SettingsLocation {
    pub section: String,
    pub preview: String,
    pub source: Option<String>,
    /// Keep the active source in the original profile field for older builds.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub other_sources: std::collections::BTreeMap<String, String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Profile {
    #[serde(flatten)]
    settings: Settings,
    #[serde(default)]
    page: String,
    #[serde(default)]
    return_page: Option<String>,
    #[serde(default)]
    settings_page: SettingsLocation,
    #[serde(default)]
    settings_window: SettingsLocation,
    #[serde(default)]
    cpu_view: CpuMode,
    #[serde(default)]
    device: Option<crate::SeriesId>,
}

impl AppState {
    pub(crate) fn settings_location(&self, floating: bool) -> SettingsLocation {
        self.inner.preferences.locations.borrow()[usize::from(floating)].clone()
    }
    pub(crate) fn remember_settings(
        &self,
        floating: bool,
        edit: impl FnOnce(&mut SettingsLocation),
    ) {
        let mut next = self.settings_location(floating);
        edit(&mut next);
        let mut locations = self.inner.preferences.locations.borrow_mut();
        let current = &mut locations[usize::from(floating)];
        if *current != next {
            *current = next;
            drop(locations);
            self.save_preferences();
        }
    }

    pub(crate) fn appearance_version(&self) -> u64 {
        (self.theme_version() << 1) | self.settings().language as u64
    }
    pub(crate) fn settings_title(&self) -> Rc<RefCell<String>> {
        let title = self.inner.preferences.title.clone();
        *title.borrow_mut() = self.settings().language.text("Settings").to_owned();
        title
    }
    pub(crate) fn settings_window(&self) -> Rc<Cell<bool>> {
        self.inner.preferences.window.clone()
    }
    fn set_settings_window(&self, visible: bool) {
        let prefs = &self.inner.preferences;
        if prefs.window.replace(visible) != visible {
            prefs
                .window_change
                .set(Some((visible, agg_gui::clock::now())));
        }
    }
    pub(crate) fn settings_window_changed_at(&self) -> Option<web_time::Instant> {
        // The window's own close button can also clear the shared cell.
        // In that case we only know when we first observed the change.
        let prefs = &self.inner.preferences;
        prefs
            .window_change
            .get()
            .filter(|(visible, _)| *visible == prefs.window.get())
            .map(|(_, time)| time)
    }
    pub fn open_settings(&self) {
        if self.settings_window().get() {
            self.set_settings_window(false);
        } else if self.settings().floating_settings && self.page() != Page::Settings {
            self.set_settings_window(true);
        } else {
            self.set_page(Page::Settings);
        }
        agg_gui::animation::request_draw();
    }
    /// Escape leaves the underlying page in place for floating Settings.
    pub(crate) fn dismiss_settings(&self) {
        if self.settings_window().get() {
            self.set_settings_window(false);
        } else if self.page() == Page::Settings {
            self.set_page(self.inner.before_settings.get());
        }
        agg_gui::animation::request_draw();
    }
    pub fn settings(&self) -> Settings {
        self.inner.preferences.current.get()
    }
    pub fn settings_version(&self) -> u64 {
        self.inner.preferences.version.get()
    }
    /// Complete diagnostics for the native shell. Settings presents shortcut
    /// errors in the row itself so the panel does not jump when a retry fails.
    pub fn settings_notice(&self) -> Option<String> {
        let general = self.settings_banner();
        let Some(Err(error)) = self.shortcut_result() else {
            return general;
        };
        let message = self.settings().language.desktop_notice(&error);
        Some(match general {
            Some(other) => format!("{other} · {message}"),
            None => message,
        })
    }
    pub(crate) fn settings_banner(&self) -> Option<String> {
        let p = &self.inner.preferences;
        let language = self.settings().language;
        let storage = p.notice.borrow().as_ref().map(|(action, detail)| {
            format!("{} · {}", language.text(action), language.text(detail))
        });
        let desktop = p.desktop_notice.borrow();
        let messages = storage
            .into_iter()
            .chain(
                desktop
                    .iter()
                    .map(|message| language.desktop_notice(message)),
            )
            .collect::<Vec<_>>();
        (!messages.is_empty()).then(|| messages.join(" · "))
    }
    /// Preserve message boundaries so a language change can translate each
    /// diagnostic independently of the native details that follow it.
    pub fn set_desktop_notice(&self, notices: impl IntoIterator<Item = String>) {
        let notice = notices
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let p = &self.inner.preferences;
        if *p.desktop_notice.borrow() != notice {
            *p.desktop_notice.borrow_mut() = notice;
            Self::changed(&p.version);
        }
    }
    /// Selecting Settings twice from a native menu should keep the panel open.
    pub fn show_settings(&self) {
        if !self.settings_window().get() {
            self.open_settings();
        }
    }
    /// Menu navigation also dismisses an open floating settings panel.
    pub fn show_summary(&self) {
        self.set_settings_window(false);
        self.set_page(Page::Summary);
        agg_gui::animation::request_draw();
    }
    pub fn enable_desktop(&self, pid: Option<crate::Pid>) {
        self.inner.preferences.pid.set(pid);
        self.inner.preferences.desktop.set(true);
    }
    /// The native shell owns the registration guard. Try exactly once per
    /// enable or retry, even if the shell synchronizes on every frame.
    pub fn sync_global_shortcut<T>(
        &self,
        guard: &mut Option<T>,
        register: impl FnOnce() -> Result<T, String>,
    ) {
        if !self.settings().global_shortcut {
            *guard = None;
            return;
        }
        let prefs = &self.inner.preferences;
        if matches!(&*prefs.shortcut.borrow(), Some(Err(_)))
            || (guard.is_some() && prefs.shortcut.borrow().is_some())
        {
            return;
        }
        // An off/on pair before the next shell pass can retain a live guard.
        let result = if guard.is_some() {
            Ok(())
        } else {
            register().map(|handle| *guard = Some(handle))
        };
        *prefs.shortcut.borrow_mut() = Some(result);
        prefs
            .shortcut_at
            .set((self.settings().motion != Motion::Off).then(agg_gui::clock::now));
        Self::changed(&prefs.shortcut_changed);
    }
    pub(crate) fn shortcut_version(&self) -> u64 {
        self.inner.preferences.shortcut_changed.get()
    }
    pub(crate) fn shortcut_result(&self) -> Option<Result<(), String>> {
        self.inner.preferences.shortcut.borrow().clone()
    }
    pub(crate) fn shortcut_result_at(&self) -> Option<web_time::Instant> {
        self.inner.preferences.shortcut_at.get()
    }
    pub(crate) fn retry_shortcut(&self) {
        if matches!(self.shortcut_result(), Some(Err(_))) {
            self.reset_shortcut();
        }
    }
    fn reset_shortcut(&self) {
        let p = &self.inner.preferences;
        p.shortcut.replace(None);
        p.shortcut_at.set(None);
        Self::changed(&p.shortcut_changed);
    }
    /// Report the live desktop capability independently of the saved icon choice.
    pub fn set_tray_restorable(&self, ready: bool) {
        if self.inner.preferences.tray_restorable.replace(ready) != ready {
            agg_gui::animation::request_draw();
        }
    }
    pub(crate) fn close_action(&self) -> crate::settings::CloseAction {
        crate::settings::closing(
            self.settings().hide_on_close,
            self.inner.preferences.tray_restorable.get(),
        )
    }
    pub(crate) fn request_quit(&self) {
        if self.is_desktop() {
            self.inner.preferences.quit_requested.set(true);
            agg_gui::animation::request_draw();
        }
    }
    pub fn take_quit_request(&self) -> bool {
        self.inner.preferences.quit_requested.take()
    }
    pub fn is_desktop(&self) -> bool {
        self.inner.preferences.desktop.get()
    }
    pub(crate) fn hidden_pid(&self) -> Option<crate::Pid> {
        if self.replaying() || self.settings().show_self {
            None
        } else {
            self.inner.preferences.pid.get()
        }
    }
    pub(crate) fn process_scale(&self) -> f32 {
        if !self.settings().per_core {
            return 1.;
        }
        self.telemetry()
            .map_or(1., |t| t.machine().cpu.logical_cores.max(1) as f32)
    }
    pub fn load_settings(&self, store: Box<dyn SettingsStore>, theme: Option<crate::ThemeChoice>) {
        self.load_settings_with_page(store, theme, None);
    }
    pub fn load_settings_with_page(
        &self,
        store: Box<dyn SettingsStore>,
        theme: Option<crate::ThemeChoice>,
        page: Option<Page>,
    ) {
        let p = &self.inner.preferences;
        let mut destination = self.page();
        let mut return_page = None;
        let result = store.load().and_then(|text| match text {
            Some(json) => {
                let profile = serde_json::from_str::<Profile>(&json).map_err(|e| e.to_string())?;
                destination = Page::from_id(&profile.page).unwrap_or(destination);
                return_page = profile
                    .return_page
                    .as_deref()
                    .and_then(Page::from_id)
                    .filter(|&page| page != Page::Settings);
                *p.locations.borrow_mut() = [profile.settings_page, profile.settings_window];
                self.inner.cpu_mode.set(profile.cpu_view);
                *self.inner.device.borrow_mut() =
                    profile.device.unwrap_or(crate::SeriesId::CpuTotal);
                let mut saved = profile.settings;
                if saved.follow_system_motion {
                    saved.motion = store.defaults().motion;
                }
                Ok(saved)
            }
            None => Ok(store.defaults()),
        });
        *p.notice.borrow_mut() = result
            .as_ref()
            .err()
            .map(|e| ("Could not read preferences", e.clone()));
        let mut settings = result.unwrap_or_else(|_| store.defaults());
        if settings.follow_system_motion {
            p.system_motion.set(settings.motion);
        }
        p.pinned_theme.set(theme.map(|_| settings.theme));
        if let Some(choice) = theme {
            settings.theme = choice;
        }
        *p.store.borrow_mut() = None;
        self.set_page(page.unwrap_or(destination));
        if destination == Page::Settings {
            self.inner
                .before_settings
                .set(return_page.unwrap_or_default());
        }
        p.pinned_page.set(page.map(|_| destination));
        *p.store.borrow_mut() = Some(store);
        self.install_settings(settings);
    }
    fn install_settings(&self, settings: Settings) {
        self.prepare_theme(settings.theme);
        let old_language = self.settings().language;
        let changed_language = old_language != settings.language;
        if self.settings().global_shortcut != settings.global_shortcut {
            self.reset_shortcut();
        }
        self.inner.preferences.current.set(settings);
        if changed_language {
            self.settings_title();
            self.refresh_monitor_language(old_language);
        }
        self.apply_theme_if_changed();
        Self::changed(&self.inner.preferences.version);
    }
    /// Update the effective rate in place without persisting an OS event.
    pub fn set_reduced_motion(&self, reduced: bool) {
        let rate = if reduced {
            Motion::Off
        } else {
            Motion::default()
        };
        self.inner.preferences.system_motion.set(rate);
        let mut prefs = self.settings();
        if prefs.follow_system_motion && prefs.motion != rate {
            prefs.motion = rate;
            self.install_settings(prefs);
        }
    }

    pub fn edit_settings(&self, edit: impl FnOnce(&mut Settings)) {
        let mut next = self.settings();
        edit(&mut next);
        if next.follow_system_motion {
            if self.settings().follow_system_motion && next.motion != self.settings().motion {
                // Direct rate edits from the host are explicit overrides too.
                next.follow_system_motion = false;
            } else {
                next.motion = self.inner.preferences.system_motion.get();
            }
        }
        if self.settings() == next {
            return;
        }
        let p = &self.inner.preferences;
        if next.theme != self.theme() {
            p.pinned_theme.set(None);
        }
        self.install_settings(next);
        self.save_preferences();
    }

    pub(super) fn save_destination(&self) {
        self.inner.preferences.pinned_page.set(None);
        self.save_preferences();
    }
    pub(super) fn save_preferences(&self) {
        let p = &self.inner.preferences;
        let mut next = self.settings();
        if let Some(saved) = p.pinned_theme.get() {
            next.theme = saved;
        }
        if let Some(store) = p.store.borrow().as_ref() {
            let page = p.pinned_page.get().unwrap_or_else(|| self.page());
            let result = serde_json::to_string_pretty(&Profile {
                settings: next,
                page: page.id().into(),
                return_page: (page == Page::Settings)
                    .then(|| self.inner.before_settings.get().id().into()),
                settings_page: self.settings_location(false),
                settings_window: self.settings_location(true),
                cpu_view: self.cpu_mode(),
                device: Some(self.device()),
            })
            .map_err(|e| e.to_string())
            .and_then(|json| store.save(&json));
            *p.notice.borrow_mut() = result.err().map(|e| ("Could not save preferences", e));
        }
    }
}
