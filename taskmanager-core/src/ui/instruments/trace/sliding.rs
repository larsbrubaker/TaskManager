//! A CPU history shifts and scales horizontally between samples except for
//! the two end segments. Retain just the traces. Grid, pointer and axes stay
//! in screen space, and the moving endpoints are always drawn from data.
use super::*;
use agg_gui::widget::BackbufferState;
use std::{cell::RefCell, ops::Range};

impl TraceGraph {
    pub(crate) fn logical_grid(mut self, count: usize, core: usize, generation: u64) -> Self {
        if count >= 8
            && !self.style.dashed_overlay()
            && !self.style.compress
            && self.style.spacing.pixels().is_none()
            && !self.traces.is_empty()
            && self
                .traces
                .iter()
                .all(|t| t.previous.is_none() && t.points.len() >= 16)
        {
            self.strip = Some(Box::new(Strip {
                style: self.style,
                history: Some(GridHistory {
                    core,
                    generation,
                    style: self.style,
                    area: self.dark_panel || self.axes.is_some(),
                    series: self
                        .traces
                        .iter()
                        .map(|t| (t.channel, t.points.clone()))
                        .collect(),
                }),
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
// Redraw a different eighth of the grid each sample. Retain the exact
// points, including gaps, so replay seeks and provider changes cannot
// substitute a different series under a matching CPU number.
struct GridHistory {
    core: usize,
    generation: u64,
    style: Settings,
    area: bool,
    series: Vec<(Channel, Vec<Option<f64>>)>,
}

impl GridHistory {
    fn follows(&self, prior: &Self) -> bool {
        self.core == prior.core
            && self.generation.checked_sub(prior.generation) == Some(1)
            && !self
                .generation
                .wrapping_add(self.core as u64)
                .is_multiple_of(8)
            && self.style == prior.style
            && self.area == prior.area
            && self.series.len() == prior.series.len()
            && self
                .series
                .iter()
                .zip(&prior.series)
                .all(|((channel, new), (old_channel, old))| {
                    channel == old_channel && old.starts_with(&new[1..]) && new.len() >= old.len()
                })
    }
}

struct Slot {
    key: u64,
    saved: Option<(GridHistory, Surface, f64)>,
}
thread_local! {
    static FREE: RefCell<Vec<Slot>> = RefCell::new((0..LIMIT)
        .map(|_| Slot { key: BackbufferState::new().id(), saved: None })
        .collect());
}

#[derive(PartialEq)]
struct Surface {
    size: (f64, f64),
    scale: f64,
    dark: bool,
    context: usize,
}

pub(super) struct Strip {
    style: Settings,
    history: Option<GridHistory>,
    key: Option<u64>,
    raster: Option<(Surface, f64)>,
}

impl Drop for Strip {
    fn drop(&mut self) {
        if let Some(key) = self.key {
            let saved = self
                .history
                .take()
                .zip(self.raster.take())
                .map(|(h, (surface, start))| (h, surface, start));
            let _ = FREE.try_with(|slots| slots.borrow_mut().push(Slot { key, saved }));
        }
    }
}

impl Strip {
    fn lease(&mut self) -> Option<u64> {
        if self.key.is_none() {
            let history = self.history.as_ref()?;
            let slot = FREE.with(|slots| {
                let mut slots = slots.borrow_mut();
                let preferred = slots
                    .iter()
                    .position(|s| {
                        s.saved
                            .as_ref()
                            .is_some_and(|(old, _, _)| old.core == history.core)
                    })
                    .or_else(|| slots.iter().rposition(|s| s.saved.is_none()));
                preferred
                    .map(|i| slots.swap_remove(i))
                    .or_else(|| slots.pop())
            })?;
            if let Some((prior, surface, start)) = slot.saved {
                if history.follows(&prior) {
                    self.raster = Some((surface, start - 1.));
                }
            }
            self.key = Some(slot.key);
        }
        self.key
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
            let axis = TimeAxis::new(self.style, w);
            // Each reuse exposes one more incoming segment. Widen the
            // live edge enough to exclude the old endpoint and its glow.
            let extra = (-start).ceil().max(0.) as usize;
            let [(l, old), (r, new)] = axis.edges(1 + extra);
            let [left, (x, span), right] = bands(width, l, r - l, scale, t.tx);
            ctx.save();
            ctx.clip_rect(x, 0., span, height);
            let (sx, dx) = axis.transform(progress - start);
            ctx.translate(dx, 0.);
            ctx.scale(sx, 1.);
            let hit = ctx.composite_retained_layer_scaled(key, width, height, 1.);
            ctx.restore();
            if hit {
                for ((x, span), part) in [(left, Part::Old(old)), (right, Part::New(new))] {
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
fn bands(width: f64, edge: f64, incoming: f64, scale: f64, tx: f64) -> [(f64, f64); 3] {
    let start = tx.floor();
    let left = (tx + edge * scale).round();
    let right = (tx + (width - edge - incoming) * scale).round();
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
            .logical_grid(count, 0, 1)
    }

    #[test]
    fn translation_follows_each_history_span() {
        for span in [Span::Normal, Span::Double, Span::Quad] {
            let style = Settings {
                span,
                ..Settings::default()
            };
            let strip = grid(style, 128).strip.unwrap();
            let axis = TimeAxis::new(strip.style, 239.);
            assert_eq!(axis.x((style.columns() - 1) as f64), 0.);
            assert!(239. - axis.x(1.) > pitch(style, 239.));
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
    fn incoming_samples_expand_only_the_right_clip() {
        let a = bands(120., 10., 0., 2., 0.);
        let b = bands(120., 10., 14., 2., 0.);
        assert_eq!(a[0], b[0]);
        assert_eq!(a[1].1 - b[1].1, 14.);
        assert_eq!(b[2].1 - a[2].1, 14.);
    }

    #[test]
    fn clips_cover_every_device_pixel_once() {
        for scale in [1., 1.25, 1.5, 2., 3.] {
            for tx in [-4.125_f64, 0., 13.25, 24.99999] {
                let mut cursor = tx.floor();
                for (x, span) in bands(111.3, 9.85, 12.45, scale, tx) {
                    assert_eq!((x * scale + tx).floor(), cursor);
                    cursor += (span * scale).ceil();
                }
                assert_eq!(cursor, tx.floor() + (111.3 * scale).ceil());
            }
        }
    }

    #[test]
    fn a_new_sample_can_reuse_only_matching_history() {
        let mut history = History::new(241);
        for i in 0..65 {
            history.push(Reading::Value(i as f32));
        }
        let make = |history: &History, smooth| {
            TraceGraph::new(Channel::Cpu)
                .styled(Settings {
                    smooth,
                    ..Settings::default()
                })
                .with_trace(Channel::Cpu, Some(history), 100.)
                .logical_grid(10, 0, history.total_pushed())
                .strip
                .unwrap()
        };
        let mut prior = make(&history, true);
        prior.lease().unwrap();
        prior.raster = Some((
            Surface {
                size: (104., 54.),
                scale: 2.,
                dark: false,
                context: 1,
            },
            0.25,
        ));
        drop(prior);
        history.push(Reading::Unavailable);
        let mut next = make(&history, true);
        next.lease().unwrap();
        assert_eq!(next.raster.as_ref().unwrap().1, -0.75);
        drop(next);
        history.push(Reading::Value(17.));
        let mut changed = make(&history, false);
        changed.lease().unwrap();
        assert!(changed.raster.is_none());
    }

    #[test]
    fn growing_history_accepts_gaps_but_rejects_replaced_data_and_skipped_samples() {
        let mut history = History::new(241);
        for i in 0..20 {
            history.push(Reading::Value(i as f32));
        }
        let make = |history: &History, generation| {
            TraceGraph::new(Channel::Cpu)
                .with_trace(Channel::Cpu, Some(history), 100.)
                .logical_grid(10, 0, generation)
                .strip
                .unwrap()
                .history
                .take()
                .unwrap()
        };
        let prior = make(&history, 20);
        history.push(Reading::Unavailable);
        assert!(make(&history, 21).follows(&prior));
        assert!(!make(&history, 22).follows(&prior));
        assert!(!make(&history, 24).follows(&make(&history, 23)));
        let mut replaced = make(&history, 21);
        replaced.series[0].1[10] = None;
        assert!(!replaced.follows(&prior));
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
            let axis = TimeAxis::new(strip.style, 104.);
            let [(l, old), (r, new)] = axis.edges(1);
            let (_, later) = axis.edges(8)[1];
            let edge = |width: f64| (width * 2.).round() as usize;
            let far = edge(axis.edges(8)[1].0);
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
                    for (part, x, edge) in [
                        (Part::Old(old), 0, edge(l)),
                        (Part::New(new), 220 - edge(r), edge(r)),
                        (Part::New(later), 220 - far, far),
                    ] {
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
