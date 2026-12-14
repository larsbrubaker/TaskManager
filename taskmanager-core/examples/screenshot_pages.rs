//! Render all pages and all discovered Performance devices at 2x in both themes.
mod gallery;
use agg_gui::screenshot::encode_png_rgba;
use gallery::{Result, H, W};
use std::{fs, path::PathBuf};
use taskmanager_core::ThemeChoice;

fn main() -> Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/pages"));
    let mut count = 0;
    gallery::render(
        &[ThemeChoice::Light, ThemeChoice::Dark],
        if std::env::args().any(|a| a == "--spanish") {
            taskmanager_core::language::Language::Spanish
        } else {
            Default::default()
        },
        |theme, name, pixels| {
            let path = root.join(theme.key());
            fs::create_dir_all(&path)?;
            fs::write(
                path.join(format!("{name}.png")),
                encode_png_rgba(pixels, W, H)?,
            )?;
            count += 1;
            Ok(())
        },
    )?;
    println!("{count} views written to {}", root.display());
    Ok(())
}
