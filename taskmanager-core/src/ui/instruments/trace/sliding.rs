//! A fixed-scale CPU history translates rigidly between samples except for
//! the two end segments. Retain just the traces. Grid, pointer and axes stay
//! in screen space, and the moving endpoints are always drawn from data.
use super::*;
use agg_gui::widget::BackbufferState;
use std::{cell::RefCell, ops::Range};

impl TraceGraph {
    pub(crate) fn logical_grid(mut self, count: usize) -> Self {
        if count >= 8
            && !self.style.dashed_overlay()
            && !self.style.compress
            && self.style.spacing.pixels().is_none()
            && !self.traces.is_empty()
            && self
                .traces
                .iter()
                .all(|t| t.previous.is_none() && t.points.len() > t.style.columns())
        {
            self.strip = Some(Box::new(Strip {
                intervals: self.style.columns() - 1,
                key: None,
                raster: None,
            }));
        }
        self
    }
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    All,
    Old(usize),
    New(usize),
}
impl Part {
    pub(super) fn range(self, count: usize) -> Range<usize> {
        match self {
            Self::All => 0..count,
            Self::Old(n) => count.saturating_sub(n)..count,
            Self::New(n) => 0..n.min(count),
        }
    }
}

// The GPU owns retained textures until its context is dropped. Recycle
// keys across samples instead of allocating one texture per chart per tick.
const LIMIT: usize = 64;
thread_local! {
    static FREE: RefCell<Vec<u64>> = RefCell::new((0..LIMIT).map(|_| BackbufferState::new().id()).collect());
}

#[derive(PartialEq)]
struct Surface {
    size: (f64, f64),
    scale: f64,
    dark: bool,
    context: usize,
}

pub(super) struct Strip {
    intervals: usize,
    key: Option<u64>,
    raster: Option<(Surface, f64)>,
}

impl Drop for Strip {
    fn drop(&mut self) {
        if let Some(key) = self.key {
            let _ = FREE.try_with(|keys| keys.borrow_mut().push(key));
        }
    }
}

impl Strip {
    fn step(&self, width: f64) -> f64 {
        width / self.intervals as f64
    }
    fn lease(&mut self) -> Option<u64> {
        if self.key.is_none() {
            self.key = FREE.with(|keys| keys.borrow_mut().pop());
        }
        self.key
    }

    fn guard(&self, width: f64) -> usize {
        // Extra samples beyond the clip for the halo and joins.
        4 + (10. / self.step(width)).ceil() as usize
    }

    pub(super) fn paint(
        &mut self,
        ctx: &mut dyn DrawCtx,
        size: (f64, f64),
        dark: bool,
        progress: f64,
        draw: impl Fn(&mut dyn DrawCtx, Part),
    ) {
        let (w, h) = size;
        let t = ctx.transform();
        let scale = t.sx;
        let (width, height) = (w + 6., h + 6.);
        if progress >= 1.
            || !ctx.supports_retained_layers()
            || scale < 1.
            || scale != t.sy
            || t.shx != 0.
            || t.shy != 0.
            || width * height * scale * scale > 131072.
            || w < 60.
        {
            return draw(ctx, Part::All);
        }
        let Some(key) = self.lease() else {
            return draw(ctx, Part::All);
        };
        // Retained layers are local to a drawing context. A different
        // target can have a previous frame under the same recycled key.
        let surface = Surface {
            size,
            scale,
            dark,
            context: std::ptr::from_ref(ctx).cast::<()>() as usize,
        };
        if let Some((_, start)) = self.raster.as_ref().filter(|(prior, _)| prior == &surface) {
            let step = self.step(w);
            let [left, (x, span), right] = bands(width, 8. + step, scale, t.tx);
            ctx.save();
            ctx.clip_rect(x, 0., span, height);
            ctx.translate(step * (start - progress), 0.);
            let hit = ctx.composite_retained_layer_scaled(key, width, height, 1.);
            ctx.restore();
            if hit {
                let n = self.guard(w);
                for ((x, span), part) in [(left, Part::Old(n)), (right, Part::New(n))] {
                    ctx.save();
                    ctx.clip_rect(x, 0., span, height);
                    draw(ctx, part);
                    ctx.restore();
                }
                return;
            }
        }
        ctx.push_retained_layer_with_alpha(key, width, height, 1.);
        draw(ctx, Part::All);
        ctx.pop_layer();
        self.raster = Some((surface, progress));
    }
}

// Split in device pixels so the clips meet even at fractional DPI.
// WGPU floors the origin and rounds the span up. Inset by a quarter
// pixel at each end to keep both roundings stable through the transform.
fn bands(width: f64, edge: f64, scale: f64, tx: f64) -> [(f64, f64); 3] {
    let start = tx.floor();
    let left = (tx + edge * scale).round();
    let right = (tx + (width - edge) * scale).round();
    let end = start + (width * scale).ceil();
    [(start, left), (left, right), (right, end)]
        .map(|(a, b)| ((a + 0.25 - tx) / scale, (b - a - 0.5) / scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Spacing, Span};

    fn grid(style: Settings, count: usize) -> TraceGraph {
        let mut history = History::new(241);
        for i in 0..241 {
            history.push(if i % 11 == 4 {
                Reading::Unavailable
            } else {
                Reading::Value((i * 37 % 100) as f32)
            });
        }
        TraceGraph::new(Channel::Cpu)
            .styled(style)
            .with_trace(Channel::Cpu, Some(&history), 100.)
            .logical_grid(count)
    }

    #[test]
    fn translation_follows_each_history_span() {
        for span in [Span::Normal, Span::Double, Span::Quad] {
            let style = Settings {
                span,
                ..Settings::default()
            };
            let strip = grid(style, 128).strip.unwrap();
            assert_eq!(strip.step(239.), pitch(style, 239.));
        }
    }

    #[test]
    fn rolling_cache_requires_solid_fixed_scale_traces() {
        let default = Settings::default();
        assert!(grid(default, 2).strip.is_none());
        assert!(grid(default, 10).strip.is_some());
        for style in [
            Settings {
                dashed: true,
                ..default
            },
            Settings {
                colored: false,
                ..default
            },
            Settings {
                spacing: Spacing::Px4,
                ..default
            },
            Settings {
                compress: true,
                ..default
            },
        ] {
            assert!(grid(style, 128).strip.is_none());
        }
    }

    #[test]
    fn clips_cover_every_device_pixel_once() {
        for scale in [1., 1.25, 1.5, 2., 3.] {
            for tx in [-4.125_f64, 0., 13.25, 24.99999] {
                let mut cursor = tx.floor();
                for (x, span) in bands(111.3, 9.85, scale, tx) {
                    assert_eq!((x * scale + tx).floor(), cursor);
                    cursor += (span * scale).ceil();
                }
                assert_eq!(cursor, tx.floor() + (111.3 * scale).ceil());
            }
        }
    }

    #[test]
    fn retained_keys_are_bounded_and_recycled() {
        let mut strips: Vec<_> = (0..LIMIT)
            .map(|_| grid(Settings::default(), 128).strip.unwrap())
            .collect();
        let keys: std::collections::HashSet<_> =
            strips.iter_mut().map(|s| s.lease().unwrap()).collect();
        assert_eq!(keys.len(), LIMIT);
        let mut extra = grid(Settings::default(), 128).strip.unwrap();
        assert_eq!(extra.lease(), None);
        let released = strips.pop().unwrap().key.unwrap();
        assert_eq!(extra.lease(), Some(released));
    }

    #[test]
    fn clipped_ends_match_full_trace_through_gaps() {
        use agg_gui::{Framebuffer, GfxCtx};
        for span in [Span::Normal, Span::Double, Span::Quad] {
            let chart = grid(
                Settings {
                    span,
                    ..Settings::default()
                },
                128,
            );
            let strip = chart.strip.as_ref().unwrap();
            let n = strip.guard(104.);
            let edge = ((8. + strip.step(104.)) * 2.).round() as usize;
            for progress in [0., 0.01, 0.6, 0.99] {
                for area in [false, true] {
                    let render = |part| {
                        let mut fb = Framebuffer::new(220, 120);
                        let mut ctx = GfxCtx::new(&mut fb);
                        ctx.scale(2., 2.);
                        chart.traces[0].paint(
                            &mut ctx,
                            (104., 54.),
                            Color::white(),
                            part,
                            progress,
                            area,
                        );
                        fb.pixels_flipped()
                    };
                    let full = render(Part::All);
                    for (part, x) in [(Part::Old(n), 0), (Part::New(n), 220 - edge)] {
                        let partial = render(part);
                        for y in 0..120 {
                            let i = 4 * (y * 220 + x);
                            assert_eq!(
                                &partial[i..i + 4 * edge],
                                &full[i..i + 4 * edge],
                                "{span:?} at {progress} x={x} y={y}"
                            );
                        }
                    }
                }
            }
        }
    }
}
