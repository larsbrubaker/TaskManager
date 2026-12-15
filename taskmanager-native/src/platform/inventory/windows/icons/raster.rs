//! Shared GDI readback for local app artwork and the Windows Settings check.
use std::ptr::{null_mut, write_bytes};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL, HICON},
};

/// Draw a borrowed icon on a grayscale background. The returned bytes
/// are top-down BGRA. Only the color channels have defined values.
///
/// # Safety
/// The caller must keep the HICON valid for both selection and drawing.
pub(super) unsafe fn draw(icon: HICON, side: i32, background: u8) -> Option<Vec<u8>> {
    if !(1..=256).contains(&side) {
        return None;
    }
    let len = (side * side * 4) as usize;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    // SAFETY: The private DC selects only our top-down DIB. At 32 bpp
    // each row occupies exactly side*4 bytes. GDI is flushed before CPU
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
                    write_bytes(bytes, background, len);
                    let ok = DrawIconEx(dc, 0, 0, icon, side, side, 0, null_mut(), DI_NORMAL);
                    if GdiFlush() != 0 && ok != 0 {
                        result = Some(std::slice::from_raw_parts(bytes, len).to_vec());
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
