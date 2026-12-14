//! Each measured sample remains a vertex. Use the same path for the area,
//! glow and foreground so the layers stay aligned on fractional frames.
use agg_gui::DrawCtx;

pub(super) fn append(
    ctx: &mut dyn DrawCtx,
    points: impl Iterator<Item = Option<(f64, f64)>>,
    smooth: bool,
    fill: bool,
) {
    let transform = ctx.transform();
    let scale_y = transform.shx.hypot(transform.sy);
    ctx.begin_path();
    let mut previous: Option<(f64, f64)> = None;
    // A final gap closes the last area just like a missing reading.
    for sample in points.chain([None]) {
        if let Some((x, y)) = sample {
            if let Some((px, py)) = previous {
                if smooth && needs_curve((y - py).abs() * scale_y) {
                    // Horizontal tangents stay inside the measured range,
                    // including at local maxima and steep reversals.
                    let middle = (x + px) * 0.5;
                    ctx.cubic_to(middle, py, middle, y, x, y);
                } else {
                    ctx.line_to(x, y)
                }
            } else if fill {
                ctx.move_to(x, 3.);
                ctx.line_to(x, y);
            } else {
                ctx.move_to(x, y)
            }
            previous = Some((x, y));
        } else {
            if fill {
                if let Some((x, _)) = previous {
                    ctx.line_to(x, 3.);
                    ctx.close_path();
                }
            }
            previous = None;
        }
    }
}

// With the two controls at the midpoint in x and horizontal tangents,
// the deviation from a chord at the same x is
// 1.5 * t * (1 - t) * (2t - 1) * dy. Its peak is sqrt(3)/12 * |dy|.
// A rise of one physical pixel stays within 0.145 px of the chord.
fn needs_curve(rise: f64) -> bool {
    rise > 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_respects_physical_scale_and_never_bridges_gaps() {
        use agg_gui::{Color, Framebuffer, GfxCtx};
        let render = |scale: f64, smooth: bool, area: bool| {
            let mut fb = Framebuffer::new(240, 100);
            let mut ctx = GfxCtx::new(&mut fb);
            ctx.scale(scale, scale);
            let points = [
                Some((4., 25.)),
                Some((48., 26.)),
                None,
                Some((72., 26.)),
                Some((116., 25.)),
            ];
            append(&mut ctx, points.into_iter(), smooth, area);
            if area {
                ctx.set_fill_color(Color::white());
                ctx.fill();
            } else {
                ctx.set_line_width(2.);
                ctx.set_stroke_color(Color::white());
                ctx.stroke();
            }
            fb.pixels_flipped()
        };
        for area in [false, true] {
            assert!(render(1., true, area) == render(1., false, area));
            let high = render(2., true, area);
            assert!(high != render(2., false, area));
            assert!(high
                .as_chunks::<{ 240 * 4 }>()
                .0
                .iter()
                .all(|row| row[120 * 4 + 3] == 0));
        }
    }

    #[test]
    fn only_nearly_flat_segments_use_the_chord() {
        assert!(!needs_curve(0.));
        assert!(!needs_curve(1.));
        assert!(needs_curve(1.01));
        for i in 0..=1000 {
            let t = f64::from(i) / 1000.;
            let x = 1.5 * t * (1. - t) + t * t * t;
            let y = (3. - 2. * t) * t * t;
            assert!((x - y).abs() < 0.145);
        }
    }
}
