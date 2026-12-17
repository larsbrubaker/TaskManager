//! Scalable LED segments and a 5×7 dot-matrix title strip. Scale is always
//! supplied by the caller. A missing measurement leaves the meter blank.

use crate::{
    theme::{Channel, ChannelPalette},
    Reading,
};
use agg_gui::{
    Color, DrawCtx, Event, EventResult, HAnchor, Rect, Size, VAnchor, Widget, WidgetBase,
};

use agg_gui::widget::{BackbufferKind, BackbufferSpec, BackbufferState};

enum Face {
    Title(String, String),
    Share(Channel),
    Activity(Channel, web_time::Instant, crate::settings::Motion),
    Meter {
        channel: Channel,
        fraction: Option<f32>,
        vertical: bool,
        ramp: bool,
        tint: Option<Color>,
    },
}

pub struct Display {
    base: WidgetBase,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    face: Face,
    // Only immutable dot-matrix headings own a retained GPU layer. New
    // readings replace the widget, giving the new strip its own cache key.
    strip: Option<Box<BackbufferState>>,
    dark_panel: bool,
    activity_frame: Option<web_time::Instant>,
    motion: Option<super::transition::Transition>,
    progress: Option<(super::Needle, f64, crate::settings::Motion)>,
}

impl Display {
    fn new(face: Face) -> Self {
        let mut base = WidgetBase::new().with_h_anchor(HAnchor::STRETCH);
        if matches!(face, Face::Meter { vertical: true, .. }) {
            base.v_anchor = VAnchor::STRETCH;
        }
        Self {
            strip: matches!(face, Face::Title(..)).then(Box::default),
            face,
            dark_panel: false,
            activity_frame: None,
            motion: None,
            progress: None,
            base,
            bounds: Rect::default(),
            children: Vec::new(),
        }
    }
    pub(crate) fn on_dark_panel(mut self) -> Self {
        self.dark_panel = true;
        self
    }
    pub fn activity(start: web_time::Instant, mode: crate::settings::Motion) -> Self {
        Self::channel_activity(Channel::Disk, start, mode)
    }
    pub fn channel_activity(
        channel: Channel,
        start: web_time::Instant,
        mode: crate::settings::Motion,
    ) -> Self {
        Self::new(Face::Activity(channel, start, mode))
    }
    /// Keep following the latest worker total even if several batches
    /// arrive between paints. Each run owns a fresh position.
    pub fn progress(
        channel: Channel,
        fraction: f64,
        position: super::Needle,
        mode: crate::settings::Motion,
    ) -> Self {
        let fraction = fraction.clamp(0., 1.);
        let mut view = Self::meter(channel, Reading::Value((fraction * 100.) as f32), false);
        view.progress = Some((position, fraction, mode));
        view
    }
    /// Fraction of the current snapshot. The count beside it stays exact.
    pub(in crate::ui) fn share(
        channel: Channel,
        fraction: f64,
        position: super::Needle,
        mode: crate::settings::Motion,
    ) -> Self {
        let mut display = Self::new(Face::Share(channel));
        display.progress = Some((position, fraction.clamp(0., 1.), mode));
        display
    }
    /// A newly known fraction fades in at the measured angle. Starting
    /// its sweep at zero would imply a previous reading that never existed.
    pub(in crate::ui) fn with_share_reveal(
        mut self,
        start: web_time::Instant,
        mode: crate::settings::Motion,
    ) -> Self {
        self.motion = Some(super::transition::Transition::share_reveal(start, mode));
        self
    }
    pub fn title(title: &str) -> Self {
        Self::headline(title, "")
    }

    pub(crate) fn headline(title: &str, reading: &str) -> Self {
        let tip = if reading.is_empty() {
            title.to_owned()
        } else {
            format!("{title}   {reading}")
        };
        Self::new(Face::Title(
            title.to_ascii_uppercase(),
            reading.to_ascii_uppercase(),
        ))
        .with_tooltip(tip)
    }
    pub fn meter(channel: Channel, percent: Reading<f32>, vertical: bool) -> Self {
        Self::new(Face::Meter {
            channel,
            fraction: percent
                .into_value()
                .filter(|n| n.is_finite())
                .map(|n| (n / 100.0).clamp(0., 1.)),
            vertical,
            ramp: channel == Channel::Cpu,
            tint: None,
        })
    }
    /// Use the previous measured level as the starting point. Gaps and
    /// freshly mounted devices have no synthetic rise from zero.
    pub fn from_level(
        self,
        previous: Reading<f32>,
        mode: crate::settings::Motion,
        at: Option<web_time::Instant>,
    ) -> Self {
        self.with_sample_transition(previous, mode, at.map(Into::into))
    }
    pub(crate) fn with_sample_transition(
        mut self,
        previous: Reading<f32>,
        mode: crate::settings::Motion,
        at: Option<crate::telemetry::state::SampleTime>,
    ) -> Self {
        let Some(at) = at else { return self };
        if let (
            Some(old),
            Face::Meter {
                fraction: Some(target),
                ..
            },
        ) = (previous.into_value().filter(|v| v.is_finite()), &self.face)
        {
            self.motion = Some(super::transition::Transition::at(
                f64::from((old / 100.).clamp(0., 1.)),
                f64::from(*target),
                mode,
                at,
            ));
        }
        self
    }
    /// Keep the default load ramp in color mode. Recorder panels stay dark in both themes.
    pub(crate) fn with_resource_colors(self, enabled: bool) -> Self {
        if enabled {
            return self;
        }
        let ink = if self.dark_panel {
            crate::theme::visuals(true).text_color
        } else {
            agg_gui::current_visuals().text_color
        };
        self.with_meter_color(ink)
    }

    /// Match a meter to its plot, including the monochrome graph setting.
    pub(crate) fn with_meter_color(mut self, color: Color) -> Self {
        if let Face::Meter { tint, ramp, .. } = &mut self.face {
            *tint = Some(color);
            *ramp = false;
        }
        self
    }

    pub fn ramp(mut self) -> Self {
        if let Face::Meter { ramp, .. } = &mut self.face {
            *ramp = true;
        }
        self
    }
}

impl Widget for Display {
    fn type_name(&self) -> &'static str {
        match self.face {
            Face::Title(..) => "VfdText",
            Face::Share(_) => "ShareRing",
            _ => "SegmentBar",
        }
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        if self.bounds.width != r.width || self.bounds.height != r.height {
            if let Some(strip) = &mut self.strip {
                strip.invalidate();
            }
        }
        self.bounds = r;
    }
    fn backbuffer_spec(&mut self) -> BackbufferSpec {
        if self.strip.is_some() {
            BackbufferSpec {
                kind: BackbufferKind::GlFbo,
                cached: true,
                ..BackbufferSpec::none()
            }
        } else {
            BackbufferSpec::none()
        }
    }
    fn backbuffer_state_mut(&mut self) -> Option<&mut BackbufferState> {
        self.strip.as_deref_mut()
    }
    fn depends_on_async_state(&self) -> bool {
        self.strip.is_none()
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
    fn layout(&mut self, size: Size) -> Size {
        match self.face {
            Face::Activity(..) => Size::new(size.width, 15.),
            Face::Title(..) => Size::new(size.width, 23.0),
            Face::Share(_) => Size::new(40., 40.),
            Face::Meter {
                vertical: false, ..
            } => Size::new(size.width, 15.0),
            _ => size,
        }
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn needs_draw(&self) -> bool {
        self.next_draw_deadline()
            .is_some_and(|t| agg_gui::clock::now() >= t)
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        if self.bounds.width.min(self.bounds.height) < 5. {
            return None;
        }
        self.progress
            .as_ref()
            .and_then(|(position, target, mode)| position.deadline(*target, *mode))
            .into_iter()
            .chain(
                self.motion
                    .as_ref()
                    .and_then(super::transition::Transition::deadline),
            )
            .chain(self.activity_frame)
            .min()
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let (w, h) = (self.bounds.width, self.bounds.height);
        if w < 5. || h < 5. {
            return;
        }
        match &self.face {
            Face::Share(channel) => {
                if let Some((position, target, mode)) = &self.progress {
                    let value = position.advance(*target, *mode);
                    let color =
                        ChannelPalette::for_look(self.dark_panel || ctx.visuals().is_dark())
                            .color(*channel);
                    let opacity = self.motion.as_mut().map_or(1., |t| t.tick() as f32);
                    if opacity > 0. {
                        share_ring(ctx, w, h, value, color.with_alpha(opacity));
                    }
                }
            }
            Face::Activity(channel, start, mode) => {
                let elapsed = agg_gui::clock::since(*start).as_secs_f64();
                let fps = f64::from(mode.fps());
                let center = if fps > 0. {
                    let frame = (elapsed * fps + 1e-6).floor();
                    self.activity_frame =
                        Some(*start + std::time::Duration::from_secs_f64((frame + 1.) / fps));
                    agg_gui::animation::request_draw_after(std::time::Duration::from_secs_f64(
                        ((frame + 1.) / fps - elapsed).max(0.),
                    ));
                    0.5 - 0.5 * (frame / fps * 3.4).cos()
                } else {
                    0.5
                };
                let color = ChannelPalette::for_look(self.dark_panel || ctx.visuals().is_dark())
                    .color(*channel);
                let cells = (w / 9.5).round().clamp(1., 96.) as usize;
                let step = w / cells as f64;
                for i in 0..cells {
                    let distance = ((i as f64 + 0.5) / cells as f64 - center).abs();
                    let glow = (1. - distance * 4.).max(0.).powi(2);
                    ctx.set_fill_color(color.with_alpha((0.16 + 0.84 * glow) as f32));
                    ctx.begin_path();
                    ctx.rounded_rect(i as f64 * step + 1., 1., step - 2., h - 2., 1.5);
                    ctx.fill();
                }
            }
            Face::Title(title, reading) => title_strip(ctx, w, h, title, reading),
            Face::Meter {
                channel,
                fraction: Some(level),
                vertical,
                ramp,
                tint,
            } => {
                let dark = self.dark_panel || ctx.visuals().is_dark();
                let palette = ChannelPalette::for_look(dark);
                let color = tint.unwrap_or_else(|| palette.color(*channel));
                let off = if dark {
                    color.with_alpha(0.15)
                } else {
                    ctx.visuals().text_color.with_alpha(0.22)
                };
                let length = if *vertical { h } else { w };
                let cells = (length / 9.5).round().clamp(1., 96.) as usize;
                let step = length / cells as f64;
                let fraction = if let Some((position, target, mode)) = &self.progress {
                    position.advance(*target, *mode) as f32
                } else {
                    self.motion.as_mut().map_or(*level, |t| t.tick() as f32)
                };
                // Fade the boundary cell, including its halo and specular edge.
                let lit = fraction * cells as f32;
                for i in 0..cells {
                    let a = i as f64 * step + 1.;
                    let width = w.min(28.);
                    let (x, y, cw, ch) = if *vertical {
                        ((w - width) * 0.5, a, width, step - 2.)
                    } else {
                        (a, 1., step - 2., h - 2.)
                    };
                    let intensity = (lit - i as f32).clamp(0., 1.);
                    let fill = if *ramp {
                        ramp_color(&palette, (i + 1) as f32 / cells as f32)
                    } else {
                        color
                    };
                    if intensity > 0. {
                        ctx.set_fill_color(fill.with_alpha(0.15 * intensity));
                        ctx.begin_path();
                        ctx.rounded_rect(x - 1., y - 1., cw + 2., ch + 2., 2.);
                        ctx.fill();
                    }
                    ctx.set_fill_color(off.lerp(fill, intensity));
                    ctx.begin_path();
                    ctx.rounded_rect(x, y, cw, ch, 1.3);
                    ctx.fill();
                    if intensity > 0. {
                        ctx.set_fill_color(Color::rgba(1., 1., 1., 0.32 * intensity));
                        ctx.begin_path();
                        ctx.rect(x + 1., y + ch - 1.3, cw - 2., 0.8);
                        ctx.fill();
                    }
                }
            }
            _ => {}
        }
    }
}

fn ramp_color(p: &ChannelPalette, level: f32) -> Color {
    if level < 0.7 {
        p.cpu.lerp(p.energy, ((level - 0.3) / 0.4).max(0.))
    } else {
        p.energy.lerp(p.kernel, (level - 0.7) / 0.3)
    }
}

fn title_strip(ctx: &mut dyn DrawCtx, w: f64, h: f64, text: &str, reading: &str) {
    ctx.set_fill_color(Color::rgb(0.032, 0.096, 0.225));
    ctx.begin_path();
    ctx.rounded_rect(0., 0., w, h, 4.);
    ctx.fill();
    let needed = if reading.is_empty() {
        text.len()
    } else {
        text.len() + reading.len().max(6) + 2
    };
    let pitch = ((w - 12.) / (needed.max(1) * 6) as f64).clamp(1., 1.85);
    let cols = ((w - 10.) / (6. * pitch)).floor() as usize;
    // At very small widths omit the secondary figure as a whole. A clipped
    // percentage could otherwise read as a different measurement.
    let reading = if cols > text.len() + reading.len() {
        reading
    } else {
        ""
    };
    let y = (h - 6. * pitch) * 0.5;
    let mut centers = Vec::with_capacity(cols * 35);
    for on in [false, true] {
        centers.clear();
        for i in 0..cols {
            let c = text.as_bytes().get(i).or_else(|| {
                i.checked_sub(cols.checked_sub(reading.len())?)
                    .and_then(|j| reading.as_bytes().get(j))
            });
            let glyph = glyph(c.copied().unwrap_or(b' '));
            for (col, bits) in glyph.iter().enumerate() {
                for row in 0..7 {
                    if ((*bits & (1 << row)) != 0) == on {
                        centers.push((
                            7. + (6 * i + col) as f64 * pitch,
                            y + (6 - row) as f64 * pitch,
                        ));
                    }
                }
            }
        }
        ctx.set_fill_color(if on {
            Color::rgb(0.29, 0.97, 1.)
        } else {
            Color::rgba(0.35, 0.72, 1., 0.12)
        });
        ctx.fill_disjoint_circles(&centers, pitch * 0.41);
    }
}

// Five column masks, least significant bit at the top.
pub(super) fn glyph(c: u8) -> [u8; 5] {
    match c {
        b'A' => [126, 9, 9, 9, 126],
        b'B' => [127, 73, 73, 73, 54],
        b'C' => [62, 65, 65, 65, 34],
        b'D' => [127, 65, 65, 65, 62],
        b'E' => [127, 73, 73, 73, 65],
        b'F' => [127, 9, 9, 9, 1],
        b'G' => [62, 65, 73, 73, 58],
        b'H' => [127, 8, 8, 8, 127],
        b'I' => [65, 65, 127, 65, 65],
        b'J' => [32, 64, 64, 64, 63],
        b'K' => [127, 8, 20, 34, 65],
        b'L' => [127, 64, 64, 64, 64],
        b'M' => [127, 2, 12, 2, 127],
        b'N' => [127, 4, 8, 16, 127],
        b'O' => [62, 65, 65, 65, 62],
        b'P' => [127, 9, 9, 9, 6],
        b'Q' => [62, 65, 81, 33, 94],
        b'R' => [127, 9, 25, 41, 70],
        b'S' => [38, 73, 73, 73, 50],
        b'T' => [1, 1, 127, 1, 1],
        b'U' => [63, 64, 64, 64, 63],
        b'V' => [31, 32, 64, 32, 31],
        b'W' => [127, 32, 16, 32, 127],
        b'X' => [99, 20, 8, 20, 99],
        b'Y' => [3, 4, 120, 4, 3],
        b'Z' => [97, 81, 73, 69, 67],
        b'0' => [62, 81, 73, 69, 62],
        b'1' => [0, 66, 127, 64, 0],
        b'2' => [98, 81, 73, 73, 70],
        b'3' => [34, 65, 73, 73, 54],
        b'4' => [24, 20, 18, 127, 16],
        b'5' => [39, 69, 69, 69, 57],
        b'6' => [62, 73, 73, 73, 50],
        b'7' => [1, 113, 9, 5, 3],
        b'8' => [54, 73, 73, 73, 54],
        b'9' => [38, 73, 73, 73, 62],
        b'.' => [0, 96, 96, 0, 0],
        b'%' => [99, 19, 8, 100, 99],
        _ => [0; 5],
    }
}

fn share_ring(ctx: &mut dyn DrawCtx, w: f64, h: f64, value: f64, color: Color) {
    let (x, y) = (w / 2., h / 2.);
    let r = x.min(y) - 3.;
    if r <= 0. {
        return;
    }
    ctx.set_line_width(4.);
    ctx.set_stroke_color(color.with_alpha(color.a * 0.16));
    ctx.begin_path();
    ctx.circle(x, y, r);
    ctx.stroke();
    if value <= 0. {
        return;
    }
    if value >= 1. {
        ctx.set_stroke_color(color);
        ctx.begin_path();
        ctx.circle(x, y, r);
        ctx.stroke();
        return;
    }
    let steps = (value * 80.).ceil() as usize;
    ctx.begin_path();
    ctx.move_to(x, y + r);
    for i in 1..=steps {
        let a = std::f64::consts::TAU * value * i as f64 / steps as f64;
        ctx.line_to(x + r * a.sin(), y + r * a.cos());
    }
    ctx.set_stroke_color(color);
    ctx.stroke();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_titles_reuse_pixels_and_fractional_resizes_invalidate_them() {
        let mut title = Display::headline("CPU", "20%");
        let mut bar = Display::meter(Channel::Cpu, Reading::Value(20.), false);
        assert_eq!(bar.backbuffer_spec().kind, BackbufferKind::None);
        assert!(bar.backbuffer_state_mut().is_none());
        assert_eq!(title.backbuffer_spec().kind, BackbufferKind::GlFbo);
        assert!(title.backbuffer_spec().cached);
        title.set_bounds(Rect::new(0., 0., 201.2, 23.));
        let layer = title.backbuffer_state_mut().unwrap();
        let key = layer.id();
        layer.dirty = false;
        title.set_bounds(Rect::new(2., 20., 201.2, 23.));
        assert!(!title.backbuffer_state_mut().unwrap().dirty);
        title.set_bounds(Rect::new(2., 20., 201.8, 23.));
        assert!(title.backbuffer_state_mut().unwrap().dirty);
        let mut next = Display::headline("CPU", "21%");
        assert_ne!(key, next.backbuffer_state_mut().unwrap().id());
    }

    #[test]
    fn worker_progress_survives_rebuilds_and_settles() {
        use crate::settings::Motion;
        use agg_gui::{clock, Framebuffer, GfxCtx};
        let _clock = clock::scoped_virtual(None);
        let position = crate::ui::instruments::Needle::default();
        let paint = |fraction, mode| {
            let mut bar = Display::progress(Channel::Disk, fraction, position.clone(), mode);
            let mut fb = Framebuffer::new(320, 15);
            bar.set_bounds(Rect::new(0., 0., 320., 15.));
            bar.paint(&mut GfxCtx::new(&mut fb));
            assert!(!bar.needs_draw());
            bar.next_draw_deadline().is_some()
        };
        assert!(paint(0.5, Motion::Fps60));
        clock::advance(std::time::Duration::from_millis(20));
        assert!(paint(0.75, Motion::Fps60));
        let first = position.get();
        assert!(first > 0. && first < 0.75);
        for _ in 0..35 {
            clock::advance(std::time::Duration::from_millis(20));
            paint(1., Motion::Fps60);
        }
        assert!(!paint(1., Motion::Fps60));
        assert_eq!(position.get(), 1.);
        assert!(!paint(0.25, Motion::Off));
        assert_eq!(position.get(), 0.25);
    }

    #[test]
    fn changes_smaller_than_one_segment_animate_in_both_directions() {
        use crate::settings::Motion;
        use agg_gui::{clock, Framebuffer, GfxCtx};
        let _clock = clock::scoped_virtual(None);
        for vertical in [true, false] {
            for (old, new) in [(20., 24.), (24., 20.)] {
                let (w, h) = if vertical { (15, 95) } else { (95, 15) };
                let render = |m: &mut Display| {
                    let mut fb = Framebuffer::new(w, h);
                    m.set_bounds(Rect::new(0., 0., w.into(), h.into()));
                    m.paint(&mut GfxCtx::new(&mut fb));
                    fb.pixels().to_vec()
                };
                let meter = || Display::meter(Channel::Cpu, Reading::Value(new), vertical);
                let mut moving =
                    meter().from_level(Reading::Value(old), Motion::Fps60, Some(clock::now()));
                let before = render(&mut moving);
                clock::advance(std::time::Duration::from_millis(85));
                let mid = render(&mut moving);
                let end = render(&mut meter());
                assert!(before != mid && mid != end);
                clock::advance(std::time::Duration::from_millis(300));
                assert!(render(&mut moving) == end);
                assert!(!moving.needs_draw());
            }
        }
    }

    #[test]
    fn missing_readings_are_distinct_from_an_idle_meter() {
        for r in [
            Reading::Unavailable,
            Reading::Unsupported,
            Reading::Value(f32::NAN),
        ] {
            assert!(matches!(
                Display::meter(Channel::Cpu, r, true).face,
                Face::Meter { fraction: None, .. }
            ));
        }
        assert!(matches!(
            Display::meter(Channel::Cpu, Reading::Value(0.), true).face,
            Face::Meter {
                fraction: Some(0.),
                ..
            }
        ));
    }
}
