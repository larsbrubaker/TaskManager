//! Drive real row selection with the pointer parked away from the
//! table during the animation, keeping hover independent of selection.
use agg_gui::Size;
pub(super) fn select(app: &mut agg_gui::App, row: usize) -> Result<(), Box<dyn std::error::Error>> {
    use agg_gui::{widget::find_widget_screen_rect, MouseButton};
    app.layout(Size::new(1100., 700.));
    let r =
        find_widget_screen_rect(app.root(), "inventory-search").ok_or("missing inventory table")?;
    let (x, y) = (r.x + 180., 700. - r.y + 158. + row as f64 * 31.);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Default::default());
    app.on_mouse_up(x, y, MouseButton::Left, Default::default());
    app.on_mouse_move(0., 0.);
    Ok(())
}

// A read-only Windows snapshot keeps this preview independent of host data.
pub(super) struct Packaged;
impl taskmanager_core::PlatformServices for Packaged {
    fn is_demo(&self) -> bool {
        true
    }
    fn request_inventory(
        &self,
        request: taskmanager_core::platform::inventory::Request,
        reply: taskmanager_core::platform::inventory::Reply,
    ) {
        use taskmanager_core::platform::{
            inventory::{Request, StartupSource},
            parse::reports::windows_startup,
        };
        if request != Request::Startup {
            let _ = reply.send(Err("No fixture for this page".into()));
            return;
        }
        let mut report = windows_startup(concat!(
            "Audio Console.lnk\tMorgan\tC:\\Users\\Morgan\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Audio Console.lnk\tStartup\n",
            "Calendar.url\t\tC:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Calendar.url\tCommon Startup\n",
            "Operations Dashboard.appref-ms\tMorgan\tC:\\Users\\Morgan\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Operations Dashboard.appref-ms\tStartup\n",
            "Team Portal.website\tMorgan\tC:\\Users\\Morgan\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Team Portal.website\tStartup\n",
            "Daily Report.cmd\t\tC:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Daily Report.cmd\tCommon Startup\n",
            "Backup inventory.vbs\t\tC:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Backup inventory.vbs\tCommon Startup\n",
            "Daily calendar.js\tMorgan\tC:\\Users\\Morgan\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Daily calendar.js\tStartup\n",
            "Workspace.wsf\tMorgan\tC:\\Users\\Morgan\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\Workspace.wsf\tStartup\n",
            "Display Manager\tMorgan\tDisplay.exe\tHKCU\\Run\n",
            "Music\tMorgan\tMusic.exe\tHKCU\\Run\n",
            "Notes\tMorgan\tNotes.exe\tHKCU\\Run\n",
        ))
        .expect("valid startup rows");
        for (name, exe, id) in [
            ("Cloud Drive", "Cloud.exe", "Drive_demo!Drive · Sync"),
            ("Mail", "Mail.exe", "Mail_demo!Mail · Notifications"),
            ("Studio", "Studio.exe", "Studio_demo!Editor · Backup"),
            ("Team Chat", "Chat.exe", "Chat_demo!Team · SignIn"),
        ] {
            report
                .rows
                .push([name, "Morgan", exe, id].map(String::from));
            report
                .startup_sources
                .as_mut()
                .expect("Windows sources")
                .push(StartupSource::PackagedApp);
        }
        let _ = reply.send(Ok(report));
    }
    fn end_process(
        &self,
        _: taskmanager_core::ProcessKey,
        _: bool,
    ) -> Result<(), taskmanager_core::ActionError> {
        Err(taskmanager_core::ActionError::Unsupported)
    }
    fn open_url(&self, _: &str) -> Result<(), taskmanager_core::ActionError> {
        Err(taskmanager_core::ActionError::Unsupported)
    }
}
