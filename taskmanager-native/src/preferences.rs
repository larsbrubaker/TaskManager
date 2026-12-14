//! JSON preferences in the platform config folder, replaced in one rename.
mod motion;
mod watch;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
};
use taskmanager_core::{
    settings::{Settings, SettingsStore},
    APP_TITLE,
};
pub use watch::MotionWatch;
pub struct FileStore(PathBuf);
impl FileStore {
    pub fn open() -> Option<Self> {
        dirs::config_dir().map(|root| Self(root.join(APP_TITLE)))
    }
}
pub fn desktop_defaults() -> Settings {
    Settings::system_defaults(motion::system_reduced().unwrap_or(false))
}

impl SettingsStore for FileStore {
    fn defaults(&self) -> Settings {
        desktop_defaults()
    }

    fn load(&self) -> Result<Option<String>, String> {
        match fs::read_to_string(self.0.join("settings.json")) {
            Ok(json) => Ok(Some(json)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn save(&self, json: &str) -> Result<(), String> {
        fs::create_dir_all(&self.0).map_err(|e| e.to_string())?;
        let tmp = self.0.join(format!(".settings-{}.tmp", std::process::id()));
        let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        file.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(tmp, self.0.join("settings.json")).map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::{settings::Motion, AppState, ThemeChoice};
    #[test]
    fn restart_restores_edits_without_persisting_environment_override() {
        let root = std::env::temp_dir().join(format!("tm-prefs-{}", std::process::id()));
        let start = |theme| {
            let s = AppState::new();
            s.load_settings(Box::new(FileStore(root.clone())), theme);
            s
        };
        let first = start(None);
        first.set_theme(ThemeChoice::Dark);
        let second = start(Some(ThemeChoice::Light));
        assert_eq!(second.theme(), ThemeChoice::Light);
        second.edit_settings(|v| {
            v.motion = Motion::Off;
            v.global_shortcut = true;
            v.check_at_launch = true;
            v.language = taskmanager_core::language::Language::Spanish;
            v.tray = taskmanager_core::settings::MeterIcon::Both;
            v.live_icon = taskmanager_core::settings::MeterIcon::Memory;
            v.hide_on_close = true;
        });
        let third = start(None);
        assert_eq!(third.theme(), ThemeChoice::Dark);
        assert_eq!(third.settings().motion, Motion::Off);
        assert!(third.settings().hide_on_close && third.settings().global_shortcut);
        assert!(third.settings().check_at_launch);
        assert_eq!(
            third.settings().language,
            taskmanager_core::language::Language::Spanish
        );
        assert_eq!(
            third.settings().tray,
            taskmanager_core::settings::MeterIcon::Both
        );
        assert_eq!(
            third.settings().live_icon,
            taskmanager_core::settings::MeterIcon::Memory
        );
        third.edit_settings(|v| {
            v.tray = taskmanager_core::settings::MeterIcon::GpuMemory;
            v.live_icon = taskmanager_core::settings::MeterIcon::All;
        });
        let fourth = start(None);
        assert_eq!(fourth.settings(), third.settings());
        fs::remove_file(root.join("settings.json")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
