//! Restore the original application icon when the live meter is switched off.
use super::*;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSApplication, NSImage};

#[cfg(not(target_os = "macos"))]
use agg_gui_shell::winit::window::Icon;

#[derive(Default)]
pub(super) struct Dock {
    #[cfg(target_os = "macos")]
    original: Option<objc2::rc::Retained<NSImage>>,
    #[cfg(not(target_os = "macos"))]
    original: Option<Icon>,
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
        #[cfg(target_os = "linux")]
        {
            use agg_gui_shell::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = window.window_handle().map_err(|e| e.to_string())?;
            if matches!(handle.as_raw(), RawWindowHandle::Wayland(_)) {
                return if mode == MeterIcon::Off {
                    Ok(())
                } else {
                    Err("This desktop controls its own app icons".into())
                };
            }
        }
        // Keep the original alive across meter changes, including a launch
        // with a saved meter. Windows has a separate, static title bar icon.
        if self.original.is_none() {
            let image = image::load_from_memory_with_format(
                include_bytes!("../../../assets/icon/taskmanager.ico"),
                image::ImageFormat::Ico,
            )
            .map_err(|e| e.to_string())?
            .into_rgba8();
            let (width, height) = image.dimensions();
            let icon =
                Icon::from_rgba(image.into_raw(), width, height).map_err(|e| e.to_string())?;
            #[cfg(windows)]
            window.set_window_icon(Some(icon.clone()));
            self.original = Some(icon);
        }
        let icon = if mode == MeterIcon::Off {
            self.original.clone()
        } else {
            Some(Icon::from_rgba(r.pixels(mode, 64), 64, 64).map_err(|e| e.to_string())?)
        };
        #[cfg(windows)]
        {
            use agg_gui_shell::winit::platform::windows::WindowExtWindows;
            window.set_taskbar_icon(icon);
        }
        #[cfg(target_os = "linux")]
        window.set_window_icon(icon);
        Ok(())
    }
}
