//! Read the registered DisplayIcon resource on the inventory worker. No shell
//! invocation, program launch, or DLL loading is needed to render an icon.
use taskmanager_core::platform::inventory::apps::AppIcon;

// Canonical paths can carry a verbatim prefix. Validate the drive after it,
// while keeping the original spelling for extraction, including long paths.
fn drive_path(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}

fn resource(value: &str) -> Option<(&str, i32)> {
    let text = value.trim();
    let (path, index) = text
        .rsplit_once(',')
        .and_then(|(path, n)| Some((path.trim(), n.trim().parse::<i32>().ok()?)))
        .unwrap_or((text, 0));
    let path = path
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(path);
    let local = drive_path(path);
    let bytes = local.as_bytes();
    if !bytes.first()?.is_ascii_alphabetic()
        || bytes.get(1) != Some(&b':')
        || !matches!(bytes.get(2), Some(b'\\' | b'/'))
        || local[2..].contains(['"', ':', '\0'])
    {
        return None;
    }
    match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "ico" | "exe" | "dll" => Some((path, index)),
        _ => None,
    }
}

pub(in crate::platform::inventory) fn load(value: &str) -> Option<AppIcon> {
    let (path, index) = resource(value)?;
    #[cfg(windows)]
    return native::extract(path, index);
    #[cfg(not(windows))]
    {
        let _ = (path, index);
        None
    }
}

// Render onto both black and white. Their difference gives the uncovered
// fraction even for classic mask icons where GDI leaves the high byte unset.
fn compose(mut black: Vec<u8>, white: &[u8]) -> Option<AppIcon> {
    if black.len() != AppIcon::LEN || white.len() != black.len() {
        return None;
    }
    let mut visible = false;
    for (dark, light) in black
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(white.as_chunks::<4>().0.iter())
    {
        dark[3] = 255 - light[1].saturating_sub(dark[1]);
        dark.swap(0, 2);
        visible |= dark[3] > 0;
    }
    if !visible {
        return None;
    }
    agg_gui::framebuffer::unpremultiply_rgba_inplace(&mut black);
    AppIcon::new(black)
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::ptr::{null_mut, write_bytes};
    use windows_sys::Win32::{
        Graphics::Gdi::*,
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::DRIVE_FIXED,
        UI::WindowsAndMessaging::{
            DestroyIcon, DrawIconEx, PrivateExtractIconsW, DI_NORMAL, HICON,
        },
    };
    const SIDE: i32 = AppIcon::SIDE as i32;
    pub(super) fn extract(path: &str, index: i32) -> Option<AppIcon> {
        let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let drive = [u16::from(drive_path(path).as_bytes()[0]), 58, 92, 0];
        let mut handle = null_mut();
        // SAFETY: name and drive are terminated UTF16. Request one owned
        // handle and release it after both draws, including on drawing errors.
        unsafe {
            if GetDriveTypeW(drive.as_ptr()) != DRIVE_FIXED {
                return None;
            }
            let count = PrivateExtractIconsW(
                name.as_ptr(),
                index,
                SIDE,
                SIDE,
                &mut handle,
                null_mut(),
                1,
                0,
            );
            if count != 1 || handle.is_null() {
                return None;
            }
            let pixels = draw(handle, 0).zip(draw(handle, 255));
            DestroyIcon(handle);
            let (black, white) = pixels?;
            compose(black, &white)
        }
    }

    fn draw(icon: HICON, background: u8) -> Option<Vec<u8>> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE,
                biHeight: -SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        // SAFETY: The private DC selects only our top-down DIB. At 32 bpp
        // each row occupies exactly SIDE*4 bytes. GDI is flushed before CPU
        // reads and the previous object restored before deleting the bitmap.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut result = None;
            if !bitmap.is_null() {
                let old = SelectObject(dc, bitmap);
                if !old.is_null() {
                    if !bits.is_null() {
                        let bytes = bits.cast::<u8>();
                        write_bytes(bytes, background, AppIcon::LEN);
                        let ok = DrawIconEx(dc, 0, 0, icon, SIDE, SIDE, 0, null_mut(), DI_NORMAL);
                        if GdiFlush() != 0 && ok != 0 {
                            result = Some(std::slice::from_raw_parts(bytes, AppIcon::LEN).to_vec());
                        }
                    }
                    SelectObject(dc, old);
                }
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_and_indexed_resources_are_data() {
        assert_eq!(
            resource(r#""C:\Apps, Inc\Studio.exe", -9"#),
            Some((r"C:\Apps, Inc\Studio.exe", -9))
        );
        assert_eq!(resource(r"D:\Test.ico"), Some((r"D:\Test.ico", 0)));
        assert_eq!(resource(r"E:\shared.DLL,12"), Some((r"E:\shared.DLL", 12)));
        assert_eq!(
            resource(r"\\?\C:\Program Files\App\Editor.exe"),
            Some((r"\\?\C:\Program Files\App\Editor.exe", 0))
        );
        for invalid in [
            r"\\?\UNC\server\share\app.ico",
            r"\\?\GLOBALROOT\Device\app.exe",
            r"\\.\C:\app.exe",
            r"\\?\C:\app.exe:stream.ico",
            "—",
            "app.ico",
            r"\\server\share\app.ico",
            r"C:\app.exe /flag",
            r"C:\app.exe,abc",
        ] {
            assert!(resource(invalid).is_none());
        }
    }
    #[test]
    fn composites_recover_masks_and_straight_rgba() {
        let mut black = vec![0; AppIcon::LEN];
        let mut white = vec![255; AppIcon::LEN];
        assert!(compose(black.clone(), &white).is_none());
        black[..8].copy_from_slice(&[0, 0, 128, 0, 255, 12, 4, 0]);
        white[..8].copy_from_slice(&[127, 127, 255, 0, 255, 12, 4, 0]);
        let icon = compose(black, &white).unwrap();
        assert_eq!(
            &icon.pixels()[..12],
            &[255, 0, 0, 128, 4, 12, 255, 255, 0, 0, 0, 0]
        );
    }
    #[cfg(windows)]
    #[test]
    fn system_resource_renders() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(load(&format!(r"{windows}\System32\shell32.dll,0")).is_some());
    }
}
