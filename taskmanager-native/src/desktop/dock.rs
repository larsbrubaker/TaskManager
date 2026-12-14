//! Restore the original application icon when the live meter is switched off.
use super::*;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSApplication, NSImage};

#[derive(Default)]
pub(super) struct Dock {
    #[cfg(target_os = "macos")]
    original: Option<objc2::rc::Retained<NSImage>>,
}
impl Dock {
    #[cfg(target_os = "macos")]
    pub(super) fn apply(&mut self, _: &Window, mode: MeterIcon, r: Readings) -> Result<(), String> {
        use objc2::MainThreadMarker;
        use objc2_foundation::NSData;
        let mtm = MainThreadMarker::new().ok_or("Dock updates require the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        let image = if mode == MeterIcon::Off {
            let Some(image) = self.original.take() else {
                return Ok(());
            };
            image
        } else {
            if self.original.is_none() {
                self.original = Some(app.applicationIconImage().ok_or("Dock icon unavailable")?);
            }
            let png = agg_gui::screenshot::encode_png_rgba(&r.pixels(mode, 128), 128, 128)
                .map_err(|e| e.to_string())?;
            NSImage::initWithData(objc2::AllocAnyThread::alloc(), &NSData::from_vec(png))
                .ok_or("Could not create Dock icon")?
        };
        // SAFETY: image is a valid retained NSImage, and we are on the main thread.
        unsafe { app.setApplicationIconImage(Some(&image)) };
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    pub(super) fn apply(
        &mut self,
        window: &Window,
        mode: MeterIcon,
        r: Readings,
    ) -> Result<(), String> {
        use agg_gui_shell::winit::window::Icon;
        let icon = if mode == MeterIcon::Off {
            None
        } else {
            Some(Icon::from_rgba(r.pixels(mode, 64), 64, 64).map_err(|e| e.to_string())?)
        };
        #[cfg(windows)]
        {
            use agg_gui_shell::winit::platform::windows::WindowExtWindows;
            window.set_taskbar_icon(icon);
        }
        #[cfg(target_os = "linux")]
        {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() && icon.is_some() {
                return Err("This desktop controls its own app icons".into());
            }
            window.set_window_icon(icon);
        }
        Ok(())
    }
}
