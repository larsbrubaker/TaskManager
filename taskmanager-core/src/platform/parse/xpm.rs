//! Text XPM launcher icons. Read quoted pixel data only. Unsupported color
//! specifications or malformed rows leave the normal app badge in place.
use std::collections::HashMap;

fn color(value: &str) -> Option<[u8; 4]> {
    if value.eq_ignore_ascii_case("none") {
        return Some([0; 4]);
    }
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 6 | 9 | 12) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let width = hex.len() / 3;
    let max = (1u32 << (width * 4)) - 1;
    let mut rgba = [255; 4];
    for (i, v) in rgba[..3].iter_mut().enumerate() {
        let part = &hex[i * width..(i + 1) * width];
        let n = u32::from_str_radix(part, 16).ok()?;
        *v = ((n * 255 + max / 2) / max) as u8;
    }
    Some(rgba)
}

/// Return width, height and opaque or transparent RGBA pixels.
pub fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut lines = std::str::from_utf8(bytes).ok()?.lines().filter_map(|line| {
        let content = line.trim_start().strip_prefix('"')?;
        Some(content.split_once('"')?.0)
    });
    let mut header = lines.next()?.split_ascii_whitespace();
    let mut number = || header.next()?.parse::<usize>().ok();
    let (w, h, colors, cpp) = (number()?, number()?, number()?, number()?);
    if !(1..=2048).contains(&w)
        || !(1..=2048).contains(&h)
        || !(1..=65536).contains(&colors)
        || !(1..=8).contains(&cpp)
        || w * h * cpp > bytes.len()
    {
        return None;
    }
    let mut palette = HashMap::new();
    for _ in 0..colors {
        let line = lines.next()?;
        let key = line.get(..cpp)?.as_bytes();
        let mut fields = line[cpp..].split_ascii_whitespace();
        fields.find(|&s| s == "c")?;
        if palette.insert(key, color(fields.next()?)?).is_some() {
            return None;
        }
    }
    let mut pixels = Vec::with_capacity(w * h * 4);
    for _ in 0..h {
        let row = lines.next()?.as_bytes();
        if row.len() != w * cpp {
            return None;
        }
        for key in row.chunks_exact(cpp) {
            pixels.extend_from_slice(palette.get(key)?);
        }
    }
    Some((w as u32, h as u32, pixels))
}

#[test]
fn whitespace_is_pixel_data_and_malformed_icons_are_skipped() {
    let text = r##"/* XPM */
static char * app[] = {
"2 1 2 2",
"   c None",
".  c #F80",
"  . "};"##;
    let (_, _, pixels) = decode(text.as_bytes()).unwrap();
    assert_eq!(pixels, [0, 0, 0, 0, 255, 136, 0, 255]);
    for bad in ["999999 2 2 2", "2 1 2 0", "2 1 4 2", "3 1 2 2"] {
        assert!(decode(text.replace("2 1 2 2", bad).as_bytes()).is_none());
    }
    assert!(decode(text.replace("  . ", "  X ").as_bytes()).is_none());
    assert!(decode(text.replace("#F80", "#+0FF00").as_bytes()).is_none());
    assert!(decode(text.replace("#F80", "unknown").as_bytes()).is_none());
}
