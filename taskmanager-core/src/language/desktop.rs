//! Desktop settings and native notices. Translate only the application
//! prefix in diagnostics so the OS details stay intact.
use super::Language;

pub(super) fn spanish(original: &str) -> &str {
    match original {
        "Show live activity in the app icon." => "Muestra la actividad en el icono.",
        "Add a live meter with a quick access menu." => {
            "Añade un medidor con menú de acceso rápido."
        }
        "Desktop" => "Escritorio",
        "Live Dock or taskbar icon" => "Icono dinámico de la aplicación",
        "Show current activity in the app icon where supported." => {
            "Muestra la actividad en el Dock o en la barra de tareas."
        }
        "Menu bar or system tray" => "Barra de menús o bandeja",
        "Show a live meter with a menu to reopen, configure or quit." => {
            "Muestra un indicador con opciones para abrir, configurar o salir."
        }
        "Memory" => "Memoria",
        "CPU + memory" => "CPU + memoria",
        "GPU + memory" => "GPU + memoria",
        "Busiest GPU" => "GPU con mayor uso",
        "Registering shortcut…" => "Registrando el atajo…",
        "Active. Bring TaskManager forward from any app." => {
            "Activo. Trae TaskManager al frente desde cualquier aplicación."
        }
        "Shortcut unavailable." => "Atajo no disponible.",
        "Control + Shift + Escape" => "Control + Mayús + Esc",
        "Bring TaskManager forward from any app if the shortcut is free." => {
            "Trae TaskManager al frente si el atajo está disponible."
        }
        _ => super::windows::spanish(original),
    }
}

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
