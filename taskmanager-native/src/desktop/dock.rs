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
#[cfg(target_os = "macos")]
fn meter_bitmap(
    mode: MeterIcon,
    r: Readings,
    side: u32,
) -> Result<objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>, String> {
    use objc2_core_foundation::CFData;
    use objc2_core_graphics::{
        CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage,
        CGImageAlphaInfo,
    };
    // Avoid encoding and decoding a PNG on the UI thread for each sample.
    let rgba = r.pixels(mode, side);
    let side = side as usize;
    let bytes = CFData::from_bytes(&rgba);
    let provider =
        CGDataProvider::with_cf_data(Some(&bytes)).ok_or("Dock image data unavailable")?;
    // SAFETY: the sRGB name is an immutable system color-space constant.
    let srgb = unsafe { objc2_core_graphics::kCGColorSpaceSRGB };
    let rgb = CGColorSpace::with_name(Some(srgb)).ok_or("Dock color space unavailable")?;
    // SAFETY: no decode table. The provider retains a copy of side
    // complete RGBA8 rows with straight alpha last.
    unsafe {
        CGImage::new(
            side,
            side,
            8,
            32,
            side * 4,
            Some(&rgb),
            CGBitmapInfo(CGImageAlphaInfo::Last.0),
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .ok_or_else(|| "Could not create Dock icon".to_owned())
}

impl Dock {
    #[cfg(target_os = "macos")]
    pub(super) fn apply(&mut self, _: &Window, mode: MeterIcon, r: Readings) -> Result<(), String> {
        use objc2::{AllocAnyThread, MainThreadMarker};
        use objc2_app_kit::NSBitmapImageRep;
        use objc2_foundation::{NSCopying, NSSize};
        let mtm = MainThreadMarker::new().ok_or("Dock updates require the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        let image = if mode == MeterIcon::Off {
            let Some(image) = self.original.take() else {
                return Ok(());
            };
            image
        } else {
            if self.original.is_none() {
                // AppKit mutates the application image in place on each update.
                self.original = Some(
                    app.applicationIconImage()
                        .ok_or("Dock icon unavailable")?
                        .copy(),
                );
            }
            // AppKit rasterizes the application icon at the screen scale.
            // Render each size directly to keep segment edges sharp on both.
            let size = NSSize::new(128., 128.);
            let image = NSImage::initWithSize(NSImage::alloc(), size);
            for side in [128, 256] {
                let bitmap = meter_bitmap(mode, r, side)?;
                let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &bitmap);
                rep.setSize(size);
                image.addRepresentation(&rep);
            }
            image
        };
        // SAFETY: image is a valid retained NSImage, and we are on the main thread.
        unsafe { app.setApplicationIconImage(Some(&image)) };
        if mode == MeterIcon::Off {
            if let Some(restored) = app.applicationIconImage() {
                restored.setAccessibilityDescription(image.accessibilityDescription().as_deref());
            }
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    pub(super) fn describe(&self, mode: MeterIcon, r: Readings, language: Language) {
        use objc2_foundation::NSString;
        if mode == MeterIcon::Off || self.original.is_none() {
            return;
        }
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            // AppKit may install a different representation than the source image.
            if let Some(icon) = NSApplication::sharedApplication(mtm).applicationIconImage() {
                icon.setAccessibilityDescription(Some(&NSString::from_str(
                    &r.tooltip(mode, language),
                )));
            }
        }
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

#[cfg(all(test, target_os = "macos"))]
#[test]
fn dock_bitmap_preserves_the_full_resolution_rgba_meter() {
    use objc2_core_graphics::{CGDataProvider, CGImage, CGImageAlphaInfo};
    use MeterIcon::*;
    for mode in [Cpu, Memory, Both, Gpu, CpuGpu, GpuMemory, All] {
        for gpu in [None, Some(0), Some(59)] {
            let readings = Readings {
                cpu: Some(12),
                gpu,
                memory: Some(100),
            };
            for side in [128, 256] {
                let image = meter_bitmap(mode, readings, side).unwrap();
                assert_eq!(CGImage::width(Some(&image)), side as usize);
                assert_eq!(CGImage::height(Some(&image)), side as usize);
                assert_eq!(CGImage::alpha_info(Some(&image)), CGImageAlphaInfo::Last);
                let provider = CGImage::data_provider(Some(&image)).unwrap();
                let bytes = CGDataProvider::data(Some(&provider)).unwrap().to_vec();
                assert!(bytes == readings.pixels(mode, side), "{mode:?} {gpu:?}");
            }
        }
    }
}
