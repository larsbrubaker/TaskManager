//! Load launcher artwork on the inventory worker. Cache both hits and misses for
//! one listing so repeated desktop entries share pixels and refresh sees changes.
use resvg::{
    tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform},
    usvg,
};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use taskmanager_core::platform::inventory::apps::AppIcon;

pub(super) struct Icons {
    folders: Vec<PathBuf>,
    cache: HashMap<String, Option<AppIcon>>,
}

impl Icons {
    pub(super) fn new(roots: &[PathBuf]) -> Self {
        let mut folders = Vec::new();
        let legacy = dirs::home_dir().map(|d| d.join(".icons"));
        let themes = legacy
            .into_iter()
            .chain(roots.iter().map(|root| root.join("icons")));
        for theme in themes {
            for size in [
                "128x128", "scalable", "256x256", "96x96", "64x64", "512x512", "48x48", "32x32",
                "24x24", "16x16",
            ] {
                let folder = theme.join("hicolor").join(size).join("apps");
                if folder.is_dir() {
                    folders.push(folder);
                }
            }
            folders.push(theme);
        }
        folders.extend(roots.iter().map(|p| p.join("pixmaps")));
        Self {
            folders,
            cache: Default::default(),
        }
    }

    pub(super) fn get(&mut self, key: &str) -> Option<AppIcon> {
        self.cache
            .entry(key.to_owned())
            .or_insert_with(|| {
                let path = Path::new(key);
                if path.is_absolute() {
                    return load(path);
                }
                if key.contains('/') || matches!(key, "" | "." | "..") {
                    return None;
                }
                for dir in &self.folders {
                    if key.ends_with(".png") || key.ends_with(".svg") || key.ends_with(".xpm") {
                        if let Some(icon) = load(&dir.join(key)) {
                            return Some(icon);
                        }
                    } else {
                        for ext in ["png", "svg", "xpm"] {
                            if let Some(icon) = load(&dir.join(format!("{key}.{ext}"))) {
                                return Some(icon);
                            }
                        }
                    }
                }
                None
            })
            .clone()
    }
}

fn fit(w: f32, h: f32) -> Transform {
    let side = AppIcon::SIDE as f32;
    let scale = side / w.max(h);
    Transform::from_scale(scale, scale)
        .post_translate((side - w * scale) * 0.5, (side - h * scale) * 0.5)
}

fn load(path: &Path) -> Option<AppIcon> {
    const MAX_BYTES: u64 = 4 * 1024 * 1024;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "svg" | "xpm") {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let mut dest = Pixmap::new(AppIcon::SIDE, AppIcon::SIDE)?;
    if ext != "svg" {
        let image = if ext == "xpm" {
            let (w, h, pixels) = taskmanager_core::platform::parse::xpm::decode(&bytes)?;
            Pixmap::from_vec(pixels, resvg::tiny_skia::IntSize::from_wh(w, h)?)?
        } else {
            // Check IHDR before the decoder allocates its output buffer.
            if bytes.get(12..16)? != b"IHDR" {
                return None;
            }
            for dimension in bytes.get(16..24)?.as_chunks::<4>().0.iter() {
                if u32::from_be_bytes(*dimension) > 2048 {
                    return None;
                }
            }
            Pixmap::decode_png(&bytes).ok()?
        };
        let paint = PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..Default::default()
        };
        dest.draw_pixmap(
            0,
            0,
            image.as_ref(),
            &paint,
            fit(image.width() as f32, image.height() as f32),
            None,
        );
    } else {
        // Icon SVGs are self-contained vectors. Never follow file or URL references.
        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _| None),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(std::str::from_utf8(&bytes).ok()?, &options).ok()?;
        resvg::render(
            &tree,
            fit(tree.size().width(), tree.size().height()),
            &mut dest.as_mut(),
        );
    }
    let mut rgba = dest.take();
    agg_gui::framebuffer::unpremultiply_rgba_inplace(&mut rgba);
    if rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0) {
        AppIcon::new(rgba)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_vector_is_centered_straight_alpha_and_shared() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("icons/hicolor/scalable/apps");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("example.studio.svg"),r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red" opacity="0.5"/></svg>"#).unwrap();
        let mut icons = Icons::new(&[root.path().into()]);
        let icon = icons.get("example.studio").unwrap();
        let center = 4 * (60 * 120 + 60);
        assert_eq!(&icon.pixels()[..4], &[0; 4]);
        assert_eq!(&icon.pixels()[center..center + 4], &[255, 0, 0, 128]);
        assert!(std::sync::Arc::ptr_eq(
            icon.pixels(),
            icons.get("example.studio").unwrap().pixels()
        ));
        assert!(icons.get("../example.studio").is_none());
    }
    #[test]
    fn absolute_png_and_pixmap_fallback_skip_broken_artwork() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("pixmaps");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("studio.png");
        let mut image = Pixmap::new(48, 48).unwrap();
        image.fill(resvg::tiny_skia::Color::from_rgba8(0, 180, 255, 255));
        fs::write(&path, image.encode_png().unwrap()).unwrap();
        let mut icons = Icons::new(&[root.path().into()]);
        assert_eq!(
            icons.get("studio").unwrap().pixels(),
            icons.get(path.to_str().unwrap()).unwrap().pixels()
        );
        fs::write(&path, b"broken").unwrap();
        assert!(load(&path).is_none());
        assert!(icons.get("unavailable").is_none());
        let xpm = dir.join("legacy.xpm");
        fs::write(
            &xpm,
            r##"/* XPM */
"1 1 1 1",
"x c #00B4FF",
"x""##,
        )
        .unwrap();
        let legacy = icons.get("legacy").unwrap();
        assert_eq!(
            legacy.pixels(),
            icons.get(xpm.to_str().unwrap()).unwrap().pixels()
        );
        let center = 4 * (60 * 120 + 60);
        assert_eq!(&legacy.pixels()[center..center + 4], &[0, 180, 255, 255]);
    }
}
