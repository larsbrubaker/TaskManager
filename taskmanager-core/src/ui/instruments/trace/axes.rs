//! Summary scales share the trace clock. Draw in dedicated gutters so ticks
//! cannot cover a reading or be mistaken for part of the plot.
use crate::{format::format_bytes, settings::Settings, Fonts};
use agg_gui::DrawCtx;

const COUNT_EDGE: f64 = 46.;
type Range = (f64, f64);
enum Scale {
    Cpu(Option<Settings>, f64),
    Milliseconds(f64, f64),
    Watts(f64, f64),
    Count(f64, f64),
    Rate(f64, f64),
    EventRate(f64, f64),
    Memory(Option<(Range, Range)>),
    Temperature(Settings, Range, Range),
}
pub(super) struct Axes {
    fonts: Fonts,
    scale: Scale,
}
impl super::TraceGraph {
    /// Shared zero-based scale for related byte counters.
    pub(crate) fn byte_axes(mut self, fonts: &Fonts, old: f64, new: f64) -> Self {
        let mut axes = Axes::memory(fonts);
        axes.fit((0., old), (0., new));
        self.axes = Some(axes);
        self
    }

    // An event may arrive between layout and the first paint of a rebuilt
    // chart. Compute the same plot bounds for pointer events and rendering.
    pub(super) fn plot_area(&self) -> agg_gui::Rect {
        let w = self.bounds.width - 6.;
        let h = self.bounds.height - 6.;
        let band = if self.axes.is_some() && self.style.compress && h >= 60. && w >= 220. {
            15.
        } else {
            0.
        };
        let h = h - band;
        let (left, right) = self
            .axes
            .as_ref()
            .filter(|_| w >= 220. && h >= 43.)
            .map_or((0., 0.), Axes::gutters);
        agg_gui::Rect::new(3. + left, 3. + band, w - left - right, h)
    }
}

impl Axes {
    fn gutters(&self) -> (f64, f64) {
        match self.scale {
            Scale::Rate(..) | Scale::EventRate(..) => (67., 0.),
            Scale::Count(..) | Scale::Watts(..) => (COUNT_EDGE + 5., 0.),
            Scale::Milliseconds(..) => (40., 0.),
            Scale::Cpu(temp, edge) => (edge + 5., if temp.is_some() { 32. } else { 0. }),
            Scale::Temperature(..) => (48., 0.),
            Scale::Memory(Some(_)) => (60., 0.),
            Scale::Memory(None) => (0., 0.),
        }
    }

    pub fn cpu(fonts: &Fonts, style: Settings, thermal: bool) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Cpu(thermal.then_some(style), 29.),
        }
    }
    pub fn above_counts(fonts: &Fonts) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Cpu(None, COUNT_EDGE),
        }
    }
    pub fn rate(fonts: &Fonts, old: f64, new: f64) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Rate(old, new),
        }
    }
    pub fn event_rate(fonts: &Fonts, old: f64, new: f64) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::EventRate(old, new),
        }
    }
    pub fn count(fonts: &Fonts, old: f64, new: f64) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Count(old, new),
        }
    }
    pub fn watts(fonts: &Fonts, previous: f64, current: f64) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Watts(previous, current),
        }
    }
    pub fn response(fonts: &Fonts, previous: f64, current: f64) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Milliseconds(previous, current),
        }
    }
    pub fn temperature(fonts: &Fonts, style: Settings, old: Range, new: Range) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Temperature(style, old, new),
        }
    }
    pub fn memory(fonts: &Fonts) -> Self {
        Self {
            fonts: fonts.clone(),
            scale: Scale::Memory(None),
        }
    }
    pub fn fit(&mut self, old: Range, new: Range) {
        self.scale = Scale::Memory(Some((old, new)));
    }
    pub fn paint(&self, ctx: &mut dyn DrawCtx, w: f64, h: f64, t: f64, ink: agg_gui::Color) {
        let edge = self.gutters().0 - 5.;
        ctx.set_font(self.fonts.ui.clone());
        ctx.set_font_size(10.5);
        ctx.set_fill_color(ink.with_alpha(0.74));
        let mut label = |text: &str, level: f64, edge: f64, right: bool| {
            let Some(m) = ctx.measure_text(text) else {
                return;
            };
            let x = if right { edge } else { edge - m.width };
            let y = 3. + (h * level).clamp(5., h - 5.);
            ctx.fill_text(text, x, y + m.centered_baseline_y(0.));
        };
        match self.scale {
            Scale::Watts(old, new)
            | Scale::EventRate(old, new)
            | Scale::Count(old, new)
            | Scale::Rate(old, new) => {
                let top = 1. / ((1. - t) / old + t / new);
                let steps = if h >= 100. { 4 } else { 2 };
                for i in 0..=steps {
                    let level = i as f64 / steps as f64;
                    let value = top * level;
                    let text = if matches!(self.scale, Scale::Rate(..)) {
                        crate::format::rate_tick(top, level)
                    } else if matches!(self.scale, Scale::EventRate(..)) {
                        if value.fract() == 0. {
                            format!("{value:.0}")
                        } else {
                            format!("{value:.2}")
                        }
                    } else if matches!(self.scale, Scale::Count(..)) {
                        format!("{value:.0}")
                    } else {
                        format!("{value:.1} W")
                    };
                    label(&text, level, edge, false);
                }
            }
            Scale::Milliseconds(old, new) => {
                // Geometry interpolates normalized samples, so invert the
                // blended reciprocal to keep the axis on the same clock.
                let top = 1. / ((1. - t) / old + t / new);
                let text = if top < 10. {
                    format!("{top:.2}")
                } else {
                    format!("{top:.0}")
                };
                label(&text, 1., edge, false);
                label("0", 0., edge, false);
            }
            Scale::Cpu(temp, edge) => {
                let steps = if h >= 145. { 4 } else { 2 };
                for i in 0..=steps {
                    let level = i as f64 / steps as f64;
                    label(&format!("{}%", i * 100 / steps), level, edge, false);
                }
                if let Some(s) = temp {
                    for i in 0..=2 {
                        let c = i as f32 * 55.;
                        label(
                            &format!("{:.0}°", s.degrees(c)),
                            i as f64 / 2.,
                            w - 22.,
                            true,
                        );
                    }
                }
            }
            Scale::Temperature(style, (lo, hi), (low, high)) => {
                let a = (1. - t) / (hi - lo);
                let b = t / (high - low);
                let steps = if h >= 140. { 4 } else { 2 };
                for i in 0..=steps {
                    let level = i as f64 / steps as f64;
                    let c = (level + lo * a + low * b) / (a + b);
                    let degrees = style.degrees(c as f32);
                    label(&format!("{degrees:.1}°"), level, edge - 1., false);
                }
            }
            Scale::Memory(Some(((lo, hi), (low, high)))) => {
                // Blend the two normalizations, then invert at the plot edges.
                let a = (1. - t) / (hi - lo);
                let b = t / (high - low);
                for level in [0., 1.] {
                    let bytes = (level + lo * a + low * b) / (a + b);
                    label(&format_bytes(bytes.round() as u64), level, edge, false);
                }
            }
            Scale::Memory(None) => {}
        }
    }
}

// Boundaries fall midway between neighbouring columns. A fixed pixel pitch
// can crop an older region or leave unused space to the left of the data.
fn bands(w: f64, columns: usize, pitch: f64) -> [(f64, f64); 4] {
    let edge = |i: usize| (w - (i as f64 - 0.5) * pitch).clamp(0., w);
    std::array::from_fn(|i| (edge((i + 1) * columns / 4), edge(i * columns / 4)))
}

impl Axes {
    pub(super) fn compression(
        &self,
        ctx: &mut dyn DrawCtx,
        w: f64,
        h: f64,
        style: Settings,
        ink: agg_gui::Color,
    ) {
        let pitch = super::pitch(style, w);
        let regions = bands(w, style.columns(), pitch);
        ctx.set_font(self.fonts.ui.clone());
        ctx.set_font_size(10.);
        ctx.set_fill_color(ink.with_alpha(0.68));
        ctx.set_stroke_color(ink.with_alpha(0.22));
        ctx.set_line_width(1.);
        ctx.begin_path();
        for &(left, _) in &regions {
            if left > 0. {
                ctx.move_to(left + 3., 3.);
                ctx.line_to(left + 3., h + 3.);
            }
        }
        ctx.stroke();
        for ((left, right), text) in regions.into_iter().zip(["1×", "2×", "4×", "8×"]) {
            if right - left < 24. {
                continue;
            }
            if let Some(m) = ctx.measure_text(text) {
                ctx.fill_text(
                    text,
                    3. + (left + right - m.width) / 2.,
                    m.centered_baseline_y(-6.),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn band_edges_track_the_selected_pitch() {
        let fitted = bands(590., 60, 10.);
        assert_eq!(
            fitted,
            [(445., 590.), (295., 445.), (145., 295.), (0., 145.)]
        );
        assert_eq!(
            bands(200., 60, 16.),
            [(0., 200.), (0., 0.), (0., 0.), (0., 0.)]
        );
        assert_eq!(bands(500., 60, 4.)[3], (262., 322.));
    }
}
