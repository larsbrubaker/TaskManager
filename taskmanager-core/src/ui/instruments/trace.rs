//! Right-aligned history with fixed or fitted scales. Missing samples consume their
//! slot but break the path. An isolated reading still gets its own dot.

use super::transition::Transition;
use crate::settings::Settings;
use crate::theme::{Channel, ChannelPalette};
use crate::{History, Reading};
use agg_gui::{
    Color, DrawCtx, Event, EventResult, HAnchor, Rect, Size, VAnchor, Widget, WidgetBase,
};

mod axes;
mod inspection;
mod path;
mod sliding;
pub(in crate::ui) use inspection::LinkedCursor;

pub const SAMPLES: usize = 60;

fn pitch(style: Settings, width: f64) -> f64 {
    style
        .spacing
        .pixels()
        .map_or(width / (style.columns() - 1) as f64, |px| px as f64)
}

struct Trace {
    style: Settings,
    channel: Channel,
    points: Vec<Option<f64>>,
    readings: std::rc::Rc<Vec<Reading<f32>>>,
    previous: Option<Vec<Option<f64>>>,
    moving: usize,
}

impl Trace {
    fn new(
        channel: Channel,
        history: &History,
        prior_ceiling: f64,
        ceiling: f64,
        style: Settings,
    ) -> Self {
        let mut trace = Self::from_samples(channel, style.visible(history), (0., ceiling), style);
        if style.compress || prior_ceiling != ceiling {
            let (prior, moving) = history.previous_window(style.columns(), style.regions());
            trace.previous = Some(normalize(prior, (0., prior_ceiling)));
            trace.moving = moving;
        } else if let Some(oldest) = history.iter().rev().nth(style.columns()) {
            // With fixed axes and no bucketing both frames share all but one sample.
            trace.points.push(normalized(oldest, (0., ceiling)));
        }
        trace
    }

    fn from_samples(
        channel: Channel,
        samples: Vec<Reading<f32>>,
        range: (f64, f64),
        style: Settings,
    ) -> Self {
        Self {
            channel,
            points: samples
                .iter()
                .rev()
                .map(|&r| normalized(r, range))
                .collect(),
            readings: samples.into(),
            previous: None,
            moving: style.columns(),
            style,
        }
    }

    fn paint(
        &self,
        ctx: &mut dyn DrawCtx,
        (width, height): (f64, f64),
        color: Color,
        part: sliding::Part,
        progress: f64,
        area: bool,
    ) {
        // Slide older readings one column left while revealing the incoming
        // segment at the right edge. Interpolate only adjacent valid samples.
        let pitch = pitch(self.style, width);
        // Keep one point past the edge for the crossing segment, including
        // during a slide. Never connect across an unavailable slot.
        let count = ((width + 3.) / pitch).ceil() as usize + 2;
        let columns = self.style.columns();
        let before = self
            .previous
            .as_deref()
            .unwrap_or_else(|| self.points.get(1..).unwrap_or_default());
        let settled = progress >= 1. || before.is_empty();
        let incoming = !settled && progress > 0.;
        let len = if settled {
            self.points.len().min(columns)
        } else {
            before.len() + usize::from(incoming)
        };
        let count = count.min(len);
        let position = |i: usize| -> Option<(f64, f64)> {
            let point = |slot: f64, v: f64| (3. + width - slot * pitch, 3. + v * height);
            if settled {
                return self.points[i].map(|v| point(i as f64, v));
            }
            let tween = |from: f64, to: f64| from + (to - from) * progress;
            if incoming && i == 0 {
                let to = self.points[0]?;
                return Some(point(0., tween(before[0].unwrap_or(to), to)));
            }
            let j = i - usize::from(incoming);
            let from = before[j]?;
            let target = (j + usize::from(j < self.moving)).min(columns - 1);
            // The two sides of a merge meet at their new average. A gap
            // keeps its own slot and is never interpolated from a neighbour.
            let to = self.points.get(target).copied().flatten().unwrap_or(from);
            Some(point(tween(j as f64, target as f64), tween(from, to)))
        };

        let range = part.range(count);
        let layers = [
            (0., color.with_alpha(0.095)),
            (5.0, color.with_alpha(0.13)),
            (1.8, color),
        ];
        for &(weight, ink) in &layers[usize::from(!area)..] {
            let fill = weight == 0.;
            if fill {
                ctx.set_fill_color(ink);
            } else {
                ctx.set_stroke_color(ink);
                ctx.set_line_width(weight);
            }
            path::append(ctx, range.clone().map(position), self.style.smooth, fill);
            if fill {
                ctx.fill()
            } else {
                ctx.stroke()
            }
        }
        ctx.set_fill_color(color);
        for i in range {
            let Some((x, y)) = position(i) else { continue };
            if i == 0
                || (position(i - 1).is_none() && (i + 1 == count || position(i + 1).is_none()))
            {
                ctx.begin_path();
                if area && i == 0 {
                    ctx.move_to(x + 2.5, y);
                    ctx.line_to(x - 4.5, y + 3.5);
                    ctx.line_to(x - 4.5, y - 3.5);
                    ctx.close_path();
                } else {
                    ctx.circle(x, y, if i == 0 { 2.8 } else { 1.6 });
                }
                ctx.fill();
            }
        }
    }
}

fn normalized(reading: Reading<f32>, (floor, ceiling): (f64, f64)) -> Option<f64> {
    let value = reading.into_value()?;
    (value.is_finite() && floor.is_finite() && ceiling.is_finite() && ceiling > floor)
        .then(|| ((f64::from(value) - floor) / (ceiling - floor)).clamp(0., 1.))
}
fn normalize(samples: Vec<Reading<f32>>, range: (f64, f64)) -> Vec<Option<f64>> {
    samples
        .into_iter()
        .rev()
        .map(|r| normalized(r, range))
        .collect()
}
fn bounds(samples: &[Reading<f32>]) -> Option<(f64, f64)> {
    let mut values = samples
        .iter()
        .copied()
        .filter_map(Reading::into_value)
        .filter(|v| v.is_finite())
        .map(f64::from);
    let first = values.next()?;
    Some(values.fold((first, first), |(low, high), v| (low.min(v), high.max(v))))
}
fn fitted(samples: &[Reading<f32>], increment: f64) -> Option<(f64, f64)> {
    let (min, max) = bounds(samples)?;
    Some((
        ((min / increment - 0.5).floor() * increment).max(0.),
        (max / increment + 0.5).ceil() * increment,
    ))
}

pub struct TraceGraph {
    axes: Option<axes::Axes>,
    inspection: Option<inspection::Inspection>,
    base: WidgetBase,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    traces: Vec<Trace>,
    slide: Option<Transition>,
    strip: Option<Box<sliding::Strip>>,
    style: Settings,
    still: bool,
    dark_panel: bool,
    sampled_at: Option<crate::telemetry::state::SampleTime>,
    channel: Channel,
}

impl TraceGraph {
    pub fn new(channel: Channel) -> Self {
        Self {
            axes: None,
            inspection: None,
            base: WidgetBase::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH),
            bounds: Rect::default(),
            children: Vec::new(),
            channel,
            traces: Vec::new(),
            slide: None,
            strip: None,
            style: Settings::default(),
            still: false,
            dark_panel: false,
            sampled_at: None,
        }
    }

    pub(crate) fn percent_axes(mut self, fonts: &crate::Fonts, thermal: bool) -> Self {
        self.axes = Some(axes::Axes::cpu(fonts, self.style, thermal));
        self
    }

    /// Share the exact horizontal plot area with a linked thread-count graph.
    pub(crate) fn percent_above_counts(mut self, fonts: &crate::Fonts) -> Self {
        self.axes = Some(axes::Axes::above_counts(fonts));
        self
    }

    pub(crate) fn rate_axes(mut self, fonts: &crate::Fonts, old: f64, new: f64) -> Self {
        self.axes = Some(axes::Axes::rate(fonts, old, new));
        self
    }

    pub(crate) fn event_rate_axes(mut self, fonts: &crate::Fonts, old: f64, new: f64) -> Self {
        self.axes = Some(axes::Axes::event_rate(fonts, old, new));
        self
    }

    pub(crate) fn count_axes(mut self, fonts: &crate::Fonts, old: f64, new: f64) -> Self {
        self.axes = Some(axes::Axes::count(fonts, old, new));
        self
    }

    pub(crate) fn watt_axes(mut self, fonts: &crate::Fonts, old: f64, new: f64) -> Self {
        self.axes = Some(axes::Axes::watts(fonts, old, new));
        self
    }

    pub(crate) fn response_axes(mut self, fonts: &crate::Fonts, old: f64, new: f64) -> Self {
        self.axes = Some(axes::Axes::response(fonts, old, new));
        self
    }

    pub(crate) fn memory_axes(mut self, fonts: &crate::Fonts) -> Self {
        self.axes = Some(axes::Axes::memory(fonts));
        self
    }

    pub(crate) fn on_dark_panel(mut self) -> Self {
        self.dark_panel = true;
        self
    }

    pub fn styled(mut self, style: Settings) -> Self {
        self.style = style;
        self
    }
    pub(crate) fn sampled(mut self, at: Option<crate::telemetry::state::SampleTime>) -> Self {
        self.sampled_at = at;
        self.still = at.is_none();
        self
    }
    pub fn still(mut self) -> Self {
        self.still = true;
        self
    }

    /// Fit the visible samples to whole increments with headroom at each edge.
    /// Return the exact scale so callers can label it alongside the graph.
    pub fn fit_nonnegative(&mut self, history: &History, increment: f64) -> Option<(f64, f64)> {
        if !increment.is_finite() || increment <= 0.0 {
            return None;
        }
        let current = self.style.visible(history);
        let range = fitted(&current, increment)?;
        let mut trace = Trace::from_samples(self.channel, current, range, self.style);
        let (prior, moving) = history.previous_window(self.style.columns(), self.style.regions());
        let old_range = fitted(&prior, increment).unwrap_or(range);
        if let Some(axes) = self.axes.as_mut() {
            axes.fit(old_range, range);
        }
        trace.previous = Some(normalize(prior, old_range));
        trace.moving = moving;
        self.traces.push(trace);
        Some(range)
    }

    /// Fit each sensor independently or use a shared scale for comparisons.
    pub(crate) fn temperature(
        mut self,
        history: Option<&History>,
        fonts: Option<&crate::Fonts>,
        fit: bool,
    ) -> Self {
        let range = |samples: &[Reading<f32>]| {
            let Some((lo, hi)) = bounds(samples) else {
                return (0., 110.);
            };
            if fit {
                ((lo - 0.5).floor(), (hi + 0.5).ceil())
            } else {
                (
                    (lo / 10.).floor().min(0.) * 10.,
                    (hi / 10.).ceil().max(11.) * 10.,
                )
            }
        };
        let current = history.map(|h| self.style.visible(h)).unwrap_or_default();
        let new = range(&current);
        let (prior, moving) = history
            .map(|h| h.previous_window(self.style.columns(), self.style.regions()))
            .unwrap_or_default();
        let old = range(&prior);
        if let Some(f) = fonts {
            self.axes = Some(axes::Axes::temperature(f, self.style, old, new));
        }
        let mut trace = Trace::from_samples(self.channel, current, new, self.style);
        trace.previous = Some(normalize(prior, old));
        trace.moving = moving;
        self.traces.push(trace);
        self
    }

    pub fn with_trace(self, channel: Channel, history: Option<&History>, ceiling: f64) -> Self {
        self.with_scale(channel, history, ceiling, ceiling)
    }
    /// Keep both series on a shared range throughout an adaptive scale change.
    pub(crate) fn with_scale(
        mut self,
        channel: Channel,
        history: Option<&History>,
        prior: f64,
        ceiling: f64,
    ) -> Self {
        if let Some(history) = history {
            self.traces
                .push(Trace::new(channel, history, prior, ceiling, self.style));
        }
        self
    }
}

impl Widget for TraceGraph {
    fn type_name(&self) -> &'static str {
        "TraceGraph"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }
    fn layout(&mut self, available: Size) -> Size {
        available
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        if let Some(probe) = &self.inspection {
            return probe.event(self, event);
        }
        EventResult::Ignored
    }

    fn needs_draw(&self) -> bool {
        self.next_draw_deadline()
            .is_some_and(|t| agg_gui::clock::now() >= t)
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        if self.bounds.width.min(self.bounds.height) <= 6. {
            return None;
        }
        self.slide.as_ref().and_then(Transition::deadline)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let (w, h) = (self.bounds.width - 6.0, self.bounds.height - 6.0);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        // Hidden charts need no wakes. Re-enter on the original sample clock.
        if !agg_gui::widget::is_local_rect_in_paint_clip(
            ctx,
            0.,
            0.,
            self.bounds.width,
            self.bounds.height,
        ) {
            self.slide = None;
            return;
        }
        let pointer = self
            .inspection
            .as_ref()
            .and_then(|probe| probe.pointer(self, ctx));
        // A merged bucket has no single source position. Replay also
        // needs settled columns for exact seek targets.
        if pointer.is_some()
            && (self.style.compress || self.sampled_at.is_none_or(|t| t.next.is_some()))
        {
            self.still = true;
            self.slide = None;
        }
        if !self.still
            && self.slide.is_none()
            && self
                .traces
                .iter()
                .any(|t| t.points.len() > 1 && t.points.iter().any(Option::is_some))
        {
            self.slide = Some(match self.sampled_at {
                Some(at) => {
                    Transition::history(self.style.motion, at, self.style.interval.duration())
                }
                None => Transition::new(0., 1., self.style.motion),
            });
        }
        let progress = self.slide.as_mut().map_or(1., Transition::tick);
        ctx.save();
        let visuals = if self.dark_panel {
            crate::theme::visuals(true)
        } else {
            ctx.visuals()
        };
        let rect = self.plot_area();
        let bands = self.axes.as_ref().filter(|_| rect.y > 3.);
        if bands.is_some() {
            ctx.translate(0., rect.y - 3.);
        }
        if let Some(axes) = self.axes.as_ref().filter(|_| rect.x > 3.) {
            axes.paint(ctx, w, rect.height, progress, visuals.text_color);
        }
        ctx.translate(rect.x - 3., 0.);
        let (w, h) = (rect.width, rect.height);
        let palette = ChannelPalette::for_look(visuals.is_dark());
        let text_color = visuals.text_color;
        let color = if self.style.colored {
            palette.color(self.channel)
        } else {
            visuals.text_dim
        };
        // Keep fine grid lines from crowding small multiples.
        let fine = if h < 90. || w < 190. {
            (12, 8, 0.065)
        } else {
            (30, 20, 0.08)
        };
        for (columns, rows, alpha) in [fine, (6, 4, 0.2)] {
            ctx.set_stroke_color(color.with_alpha(alpha));
            ctx.set_line_width(0.8);
            ctx.begin_path();
            for i in 1..columns {
                let x = 3.0 + w * i as f64 / columns as f64;
                ctx.move_to(x, 3.0);
                ctx.line_to(x, h + 3.0);
            }
            // Separate the two sets of parallel lines. A single stroked path
            // makes the GPU tessellator split every crossing into polygons.
            ctx.stroke();
            ctx.begin_path();
            for i in 1..rows {
                let y = 3.0 + h * i as f64 / rows as f64;
                ctx.move_to(3.0, y);
                ctx.line_to(w + 3.0, y);
            }
            ctx.stroke();
        }
        ctx.set_stroke_color(color.with_alpha(0.6));
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.rounded_rect(3.0, 3.0, w, h, 2.0);
        ctx.stroke();
        if let Some(axes) = bands {
            axes.compression(ctx, w, h, self.style, text_color);
        }
        ctx.clip_rect(0., 0., w + 6., h + 6.);
        let paint = |ctx: &mut dyn DrawCtx, part| {
            for (i, trace) in self.traces.iter().enumerate() {
                let dashed = i > 0 && self.style.dashed_overlay();
                if dashed {
                    ctx.set_line_dash(if i == 1 { &[6., 4.] } else { &[2., 3.] }, 0.);
                }
                let line = if self.style.colored {
                    palette.color(trace.channel)
                } else {
                    text_color
                };
                trace.paint(
                    ctx,
                    (w, h),
                    line,
                    part,
                    progress,
                    i == 0 && (self.axes.is_some() || self.dark_panel),
                );
                if dashed {
                    ctx.set_line_dash(&[], 0.);
                }
            }
        };
        if let Some(strip) = &mut self.strip {
            strip.paint(ctx, (w, h), visuals.is_dark(), progress, paint);
        } else {
            paint(ctx, sliding::Part::All);
        }
        if let Some(probe) = &self.inspection {
            probe.paint(self, ctx, pointer, rect, progress);
        }
        ctx.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temperature_fit_keeps_negative_values_and_gaps() {
        let mut history = History::new(60);
        for r in [
            Reading::Value(-3.),
            Reading::Unavailable,
            Reading::Value(-2.),
        ] {
            history.push(r);
        }
        let graph = TraceGraph::new(Channel::Thermals).temperature(Some(&history), None, true);
        assert_eq!(graph.traces[0].points, [Some(2. / 3.), None, Some(1. / 3.)]);
    }

    #[test]
    fn fit_uses_only_visible_values_and_handles_flat_series() {
        let mut h = History::new(100);
        let mut graph = TraceGraph::new(Channel::Memory);
        assert_eq!(graph.fit_nonnegative(&h, 1.0), None);
        h.push(Reading::Value(500.0));
        h.pad_unavailable(59);
        h.push(Reading::Value(18.0));
        assert_eq!(graph.fit_nonnegative(&h, 1.0), Some((17.0, 19.0)));
        assert_eq!(graph.traces[0].points[0], Some(0.5));
    }

    #[test]
    fn newest_first_preserves_gaps_and_real_zero() {
        let mut h = History::new(100);
        for value in [
            Reading::Value(0.0),
            Reading::Unavailable,
            Reading::Value(10.0),
            Reading::Unsupported,
            Reading::Value(20.0),
        ] {
            h.push(value);
        }
        assert_eq!(
            Trace::new(Channel::Cpu, &h, 20.0, 20.0, Settings::default()).points,
            [Some(1.0), None, Some(0.5), None, Some(0.0)]
        );
    }
}

#[cfg(test)]
mod motion {
    use super::*;
    use agg_gui::{clock, Framebuffer, GfxCtx};
    fn paint(graph: &mut TraceGraph) -> Vec<u8> {
        graph.set_bounds(Rect::new(0., 0., 596., 120.));
        let mut fb = Framebuffer::new(596, 120);
        graph.paint(&mut GfxCtx::new(&mut fb));
        fb.pixels_flipped()
    }

    #[test]
    fn transfer_ticks_move_with_the_plot_across_a_unit_change() {
        let _time = clock::scoped_virtual(None);
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let mut history = History::default();
        for _ in 0..60 {
            history.push(Reading::Value(32768.));
        }
        let graph = |h: &History, old, new| {
            TraceGraph::new(Channel::Network)
                .on_dark_panel()
                .rate_axes(&fonts, old, new)
                .with_scale(Channel::Network, Some(h), old, new)
        };
        let (lo, hi) = (65536., 2097152.);
        let before = paint(&mut graph(&history, lo, lo).still());
        history.push(Reading::Value(1500000.));
        let mut next = graph(&history, lo, hi);
        let after = paint(&mut graph(&history, lo, hi).still());
        assert!(paint(&mut next) == before);
        clock::advance(std::time::Duration::from_millis(75));
        let moving = paint(&mut next);
        for pixels in [0..64 * 4, 71 * 4..590 * 4] {
            let region = |frame: &[u8]| {
                frame
                    .as_chunks::<{ 596 * 4 }>()
                    .0
                    .iter()
                    .flat_map(|row| row[pixels.clone()].iter().copied())
                    .collect::<Vec<_>>()
            };
            assert!(region(&before) != region(&moving));
            assert!(region(&moving) != region(&after));
        }
        clock::advance(std::time::Duration::from_millis(400));
        assert!(paint(&mut next) == after);
    }

    #[test]
    fn older_buckets_stay_put_as_a_partial_bucket_fills() {
        let _time = clock::scoped_virtual(None);
        let mut history = History::default();
        for i in 0..240 {
            history.push(Reading::Value((i * 17 % 91) as f32));
        }
        let graph = |h: &History| {
            TraceGraph::new(Channel::Cpu)
                .styled(Settings {
                    compress: true,
                    ..Default::default()
                })
                .with_trace(Channel::Cpu, Some(h), 100.)
        };
        for i in 0..8 {
            let old = paint(&mut graph(&history).still());
            history.push(Reading::Value(40. + i as f32));
            let mut next = graph(&history);
            assert!(old == paint(&mut next), "jump at sample {i}");
            clock::advance(std::time::Duration::from_millis(64));
            let moving = paint(&mut next);
            assert!(moving != old);
            if i % 2 == 0 {
                assert!(old
                    .as_chunks::<{ 596 * 4 }>()
                    .0
                    .iter()
                    .zip(moving.as_chunks::<{ 596 * 4 }>().0.iter())
                    .all(|(a, b)| a[..395 * 4] == b[..395 * 4]));
            }
            clock::advance(std::time::Duration::from_millis(400));
            assert!(paint(&mut next) == paint(&mut graph(&history).still()));
        }
    }

    #[test]
    fn memory_scale_animates_on_both_arrival_and_departure_of_peak() {
        let _time = clock::scoped_virtual(None);
        let mut history = History::default();
        let graph = |h: &History| {
            let mut g = TraceGraph::new(Channel::Memory);
            g.fit_nonnegative(h, 1.);
            g
        };
        for _ in 0..60 {
            history.push(Reading::Value(15.));
        }
        for peak in [90., 15.] {
            let old = paint(&mut graph(&history).still());
            history.push(Reading::Value(peak));
            let mut next = graph(&history);
            assert!(paint(&mut next) == old);
            clock::advance(std::time::Duration::from_millis(75));
            let moving = paint(&mut next);
            assert!(old != moving && moving != paint(&mut graph(&history).still()));
            for _ in 0..59 {
                history.push(Reading::Value(15.));
            }
        }
    }

    #[test]
    fn shaded_area_breaks_at_a_missing_reading_even_in_motion() {
        let _time = clock::scoped_virtual(None);
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let mut h = History::default();
        for i in 0..60 {
            h.push(if (27..=32).contains(&i) {
                Reading::Unavailable
            } else {
                Reading::Value(80.)
            });
        }
        let mut graph = TraceGraph::new(Channel::Cpu)
            .percent_axes(&fonts, false)
            .with_trace(Channel::Cpu, Some(&h), 100.);
        let empty = paint(&mut TraceGraph::new(Channel::Cpu).percent_axes(&fonts, false));
        for delay in [0, 65, 400] {
            clock::advance(std::time::Duration::from_millis(delay));
            let frame = paint(&mut graph);
            let pixel = |x: usize| {
                let i = (596 * 80 + x) * 4;
                frame[i..i + 4] != empty[i..i + 4]
            };
            assert!(pixel(160) && pixel(490));
            assert!(!pixel(315));
        }
    }

    #[test]
    fn full_history_does_not_jump_at_the_left_edge_on_arrival() {
        let _time = clock::scoped_virtual(None);
        let mut history = History::new(61);
        for i in 0..60 {
            history.push(Reading::Value(if i == 0 { 90. } else { 20. }));
        }
        let render = |h: &History, still: bool| {
            let mut graph = TraceGraph::new(Channel::Cpu).with_trace(Channel::Cpu, Some(h), 100.);
            if still {
                graph = graph.still();
            }
            graph.set_bounds(Rect::new(0., 0., 596., 120.));
            let mut fb = Framebuffer::new(596, 120);
            graph.paint(&mut GfxCtx::new(&mut fb));
            fb.pixels_flipped()
        };
        let old = render(&history, true);
        history.push(Reading::Value(35.));
        let start = render(&history, false);
        assert!(old
            .as_chunks::<{ 596 * 4 }>()
            .0
            .iter()
            .zip(start.as_chunks::<{ 596 * 4 }>().0.iter())
            .all(|(a, b)| a[..40] == b[..40]));
        assert!(render(&history, true) != old);
    }

    #[test]
    fn advances_between_samples_then_sleeps() {
        let _time = clock::scoped_virtual(None);
        let mut h = History::new(2);
        h.push(Reading::Value(10.));
        h.push(Reading::Value(90.));
        let mut graph = TraceGraph::new(Channel::Cpu).with_trace(Channel::Cpu, Some(&h), 100.);
        graph.set_bounds(Rect::new(0., 0., 240., 120.));
        let draw = |graph: &mut TraceGraph| {
            let mut fb = Framebuffer::new(240, 120);
            graph.paint(&mut GfxCtx::new(&mut fb));
            fb.pixels_flipped()
        };
        let start = draw(&mut graph);
        assert!(!graph.needs_draw());
        assert!(graph.next_draw_deadline().unwrap() > agg_gui::clock::now());
        clock::advance(std::time::Duration::from_millis(125));
        let mid = draw(&mut graph);
        assert_ne!(start, mid);
        clock::advance(std::time::Duration::from_millis(280));
        let end = draw(&mut graph);
        assert_ne!(mid, end);
        assert!(!graph.needs_draw());
        assert!(graph.next_draw_deadline().is_none());
        assert_eq!(draw(&mut graph.still()), end);
    }
}

#[cfg(test)]
mod spacing_tests;
