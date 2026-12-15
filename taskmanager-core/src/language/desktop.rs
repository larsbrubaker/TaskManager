//! Translate only the application's diagnostic prefix. Native details may
//! contain separators and words that are also translated interface labels.
use super::Language;

impl Language {
    pub(crate) fn desktop_notice(self, message: &str) -> String {
        if self == Self::English {
            return message.to_owned();
        }
        let title = message.split(" · ").next().unwrap_or(message);
        let translated = match title {
            "Global shortcuts require an X11 desktop" => "Los atajos globales requieren X11",
            "Global shortcuts unavailable" => "Atajos globales no disponibles",
            "Control + Shift + Escape unavailable" => "Control + Mayús + Esc no disponible",
            "Tray menu unavailable" => "Menú de la bandeja no disponible",
            "Tray unavailable" => "Bandeja no disponible",
            "Could not update tray" => "No se pudo actualizar la bandeja",
            "Desktop tray disconnected" => "Bandeja del sistema desconectada",
            "Tray worker failed" => "Error del proceso de la bandeja",
            "Dock updates require the main thread" => {
                "El Dock se debe actualizar desde el hilo principal"
            }
            "Dock icon unavailable" => "Icono del Dock no disponible",
            "Could not create Dock icon" => "No se pudo crear el icono del Dock",
            "This desktop controls its own app icons" => {
                "El escritorio gestiona los iconos de las aplicaciones"
            }
            _ => return message.to_owned(),
        };
        format!("{translated}{}", &message[title.len()..])
    }
}
