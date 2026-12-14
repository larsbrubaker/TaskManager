//! Local-only review aid. Compare normalized brightness and chroma across a
//! 32 by 20 grid. The score is diagnostic and is never a pass/fail gate.
mod gallery;
use agg_gui::screenshot::encode_png_rgba;
use gallery::{Result, H, W};
use std::{fs, path::Path};
use taskmanager_core::ThemeChoice;

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(fs::File::open(path)?);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut pixels)?;
    if (frame.width, frame.height) != (W, H) {
        return Err(format!("Unexpected dimensions in {}", path.display()).into());
    }
    match frame.color_type {
        png::ColorType::Rgba => Ok(pixels),
        png::ColorType::Rgb => Ok(pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()),
        _ => Err(format!("Expected RGB or RGBA in {}", path.display()).into()),
    }
}
fn grid(image: &[u8]) -> [[f64; 3]; 640] {
    let mut cells = [[0.; 3]; 640];
    let mut n = [0.; 640];
    for (i, pixel) in image.as_chunks::<4>().0.iter().enumerate() {
        let j = (i / W as usize * 20 / H as usize) * 32 + (i % W as usize) * 32 / W as usize;
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|v| f64::from(v) / 255.);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        cells[j][0] += l;
        // Store hue as a chroma-weighted vector, stable at grey and at the hue wrap.
        cells[j][1] += r - (g + b) / 2.;
        cells[j][2] += (g - b) * 3f64.sqrt() / 2.;
        n[j] += 1.;
    }
    for (cell, count) in cells.iter_mut().zip(n) {
        for v in cell {
            *v /= count;
        }
    }
    cells
}
fn difference(a: &[u8], b: &[u8]) -> f64 {
    grid(a)
        .iter()
        .zip(grid(b))
        .map(|(x, y)| {
            let brightness = (x[0] - y[0]).abs();
            let hue = (x[1] - y[1]).hypot(x[2] - y[2]) / 2.;
            (brightness + hue) * 0.5
        })
        .sum::<f64>()
        / 640.
}
fn main() -> Result<()> {
    let out = Path::new("target/compare");
    fs::create_dir_all(out)?;
    let mut scores = String::from("view,mean_difference\n");
    gallery::render(
        &[ThemeChoice::Light],
        Default::default(),
        |_, name, ours| {
            let reference = Path::new("reference/app").join(format!("{name}.png"));
            if !reference.exists() {
                return Ok(());
            }
            let other = read(&reference)?;
            let score = difference(ours, &other);
            println!("{name:<30} {score:.4}");
            scores.push_str(&format!("{name},{score:.6}\n"));
            let stride = W as usize * 4;
            let mut pair = Vec::with_capacity(ours.len() * 2);
            for (left, right) in ours.chunks_exact(stride).zip(other.chunks_exact(stride)) {
                pair.extend_from_slice(left);
                pair.extend_from_slice(right);
            }
            fs::write(
                out.join(format!("{name}.png")),
                encode_png_rgba(&pair, W * 2, H)?,
            )?;
            Ok(())
        },
    )?;
    if scores.lines().count() == 1 {
        return Err("No matching captures under reference/app".into());
    }
    fs::write(out.join("scores.csv"), scores)?;
    Ok(())
}
