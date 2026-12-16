//! Read the actual application image back through AppKit on the event thread.
use super::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSImage};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use taskmanager_core::settings::MeterIcon;

fn current() -> Retained<NSImage> {
    NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap())
        .applicationIconImage()
        .expect("AppKit application icon")
}

fn srgb() -> objc2_core_foundation::CFRetained<CGColorSpace> {
    // SAFETY: kCGColorSpaceSRGB is a system-owned immutable constant.
    CGColorSpace::with_name(Some(unsafe { objc2_core_graphics::kCGColorSpaceSRGB })).unwrap()
}

fn read(icon: &NSImage, side: usize) -> Retained<CGImage> {
    let mut proposal = NSRect::new(NSPoint::new(0., 0.), NSSize::new(side as f64, side as f64));
    // SAFETY: proposal is writable and there are no hint objects.
    unsafe { icon.CGImageForProposedRect_context_hints(&mut proposal, None, None) }.unwrap()
}

fn raster(source: &CGImage, side: usize, rgb: &CGColorSpace) -> Vec<u8> {
    let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(side as f64, side as f64));
    let mut pixels = vec![0u8; 4 * side * side];
    {
        // SAFETY: the context has exclusive access to all rows until dropped.
        let context = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                side,
                side,
                8,
                4 * side,
                Some(rgb),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        }
        .unwrap();
        CGContext::draw_image(Some(&context), rect, Some(source));
    }
    agg_gui::framebuffer::unpremultiply_rgba_inplace(&mut pixels);
    pixels
}

pub(super) fn check_menu_image(image: &NSImage, mode: MeterIcon) {
    let pixels = raster(&read(image, 44), 44, &srgb());
    check_channels(mode, 44, &pixels);
}

pub(super) struct Original {
    native_side: usize,
    icon: Capture,
}
struct Capture {
    pixels: Vec<u8>,
    description: Option<String>,
}
pub(super) fn initial_icon(window: &Window) -> Original {
    // Ensure Off restores a real description, even for an unbundled test binary.
    current().setAccessibilityDescription(Some(&objc2_foundation::NSString::from_str(
        "Original test icon",
    )));
    let original = capture();
    assert_eq!(original.description.as_deref(), Some("Original test icon"));
    Original {
        native_side: if window.scale_factor() >= 2. {
            256
        } else {
            128
        },
        icon: original,
    }
}

fn capture() -> Capture {
    let image = current();
    Capture {
        pixels: raster(&read(&image, 256), 256, &srgb()),
        description: image.accessibilityDescription().map(|s| s.to_string()),
    }
}

pub(super) fn verify(desktop: &mut desktop::Desktop, state: &AppState, original: &Original) {
    let mode = state.settings().live_icon;
    assert!(!desktop.sync(state));
    assert_eq!(state.settings_notice(), None);
    let first = capture();
    assert!(!desktop.sync(state));
    let repeated = capture();
    assert!(first.pixels == repeated.pixels, "unstable Dock artwork");
    assert_eq!(first.description, repeated.description);
    let icon = current();
    if mode == MeterIcon::Off {
        assert!(
            repeated.pixels == original.icon.pixels,
            "original Dock artwork was not restored"
        );
        assert_eq!(repeated.description, original.icon.description);
        eprintln!("Restored original Dock icon");
        return;
    }
    assert_eq!(icon.size(), NSSize::new(128., 128.));
    let sizes: Vec<_> = icon
        .representations()
        .iter()
        .map(|r| (r.pixelsWide(), r.pixelsHigh()))
        .collect();
    let native = original.native_side;
    let n = native as isize;
    assert!(
        sizes.contains(&(n, n)),
        "{mode:?} needs {native}px artwork, found {sizes:?}"
    );
    let readings = state.desktop_readings();
    eprintln!(
        "AppKit {mode:?} sizes {sizes:?}, description {:?}",
        icon.accessibilityDescription()
    );
    let source = read(&icon, native);
    let rgb = srgb();
    let reference = readings.pixels(mode, native as u32);
    for side in [32, 64, 128, 256] {
        let pixels = raster(&source, side, &rgb);
        check_channels(mode, side, &pixels);
        if side == native {
            for (i, (actual, expected)) in pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(reference.as_chunks::<4>().0)
                .enumerate()
            {
                assert_eq!(actual[3], expected[3], "{mode:?} alpha {i}");
                if expected[3] == 255 {
                    // AppKit converts sRGB to the display profile before readback.
                    assert!(
                        actual
                            .iter()
                            .zip(expected)
                            .all(|(a, b)| a.abs_diff(*b) <= 2),
                        "{mode:?} pixel {i}: {actual:?} vs {expected:?}"
                    );
                }
            }
        }
        if side == 128 {
            save(&format!("Dock-{mode:?}"), &pixels, 128, 128);
        }
    }
    assert_eq!(
        icon.accessibilityDescription().map(|s| s.to_string()),
        Some(readings.tooltip(mode, state.settings().language))
    );
    eprintln!("Verified Dock meter {mode:?} at 32, 64, 128 and 256 pixels");
}

// Changing the language must refresh the spoken readings without repainting
// the artwork. A changed measurement must replace both at the same time.
pub(super) fn check_updates(desktop: &mut desktop::Desktop, state: &AppState, original: &Original) {
    use taskmanager_core::language::Language;
    let initial = capture();
    let before = state.desktop_readings();
    for language in [Language::Spanish, Language::English] {
        state.edit_settings(|p| p.language = language);
        verify(desktop, state, original);
        assert!(capture().pixels == initial.pixels);
    }
    for _ in 0..10 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        if before != state.desktop_readings() {
            break;
        }
    }
    assert_ne!(before, state.desktop_readings());
    verify(desktop, state, original);
    assert!(capture().pixels != initial.pixels);
}
