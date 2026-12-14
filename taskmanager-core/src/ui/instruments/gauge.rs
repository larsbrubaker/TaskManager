//! An analog dial for measured benchmark throughput. Tick labels follow a
//! variable scale. The readout stays exact as the needle catches up.
use crate::{settings::Motion, Fonts};
use agg_gui::{animation, clock};
use agg_gui::{
    paints::RadialGradientPaint, Color, DrawCtx, Event, EventResult, HAnchor, Rect, Size, VAnchor,
    Widget, WidgetBase,
};
use std::{cell::Cell, rc::Rc};

/// Reused across widget replacements. Exponential tracking samples the
/// current target without resetting the clock when a worker reports progress.
#[derive(Default, Clone)]
pub struct Needle {
    position: Rc<Cell<f64>>,
    last: Rc<Cell<Option<web_time::Instant>>>,
}
impl Needle {
    pub(in crate::ui) fn settled(value: f64) -> Self {
        Self {
            position: Rc::new(Cell::new(value)),
            ..Self::default()
        }
    }
    pub(super) fn get(&self) -> f64 {
        self.position.get()
    }
    pub(super) fn deadline(&self, target: f64, mode: Motion) -> Option<web_time::Instant> {
        if mode == Motion::Off || target == self.get() {
            return None;
        }
        Some(self.last.get()? + std::time::Duration::from_secs_f64(1. / f64::from(mode.fps())))
    }
    pub(super) fn advance(&self, target: f64, mode: Motion) -> f64 {
        let now = clock::now();
        let last = self.last.get().unwrap_or(now);
        let elapsed = now.saturating_duration_since(last);
        let interval = std::time::Duration::from_secs_f64(1. / f64::from(mode.fps().max(1)));
        if mode == Motion::Off || (target - self.get()).abs() < 0.001 {
            self.position.set(target);
            self.last.set(Some(now));
            return target;
        }
        // Keep the original cadence even if a frame is late. Advance at most
        // once per paint and bound the jump after the window was hidden.
        let remainder =
            std::time::Duration::from_nanos((elapsed.as_nanos() % interval.as_nanos()) as u64);
        self.last.set(Some(now - remainder));
        if elapsed >= interval {
            let step = (elapsed - remainder).as_secs_f64().min(0.04);
            let next = target + (self.get() - target) * (-step * 13.).exp();
            self.position.set(if (target - next).abs() < 0.001 {
                target
            } else {
                next
            });
        }
        if target != self.get() {
            animation::request_draw_after(interval - remainder);
        }
        self.get()
    }
}
pub struct Gauge {
    base: WidgetBase,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    fonts: Fonts,
    title: String,
    unit: &'static str,
    value: Option<f64>,
    ceiling: f64,
    position: Needle,
    target: f64,
    motion: Motion,
}
impl Gauge {
    pub fn new(
        f: &Fonts,
        title: &str,
        unit: &'static str,
        value: Option<f64>,
        scale: f64,
        position: Needle,
        motion: Motion,
    ) -> Self {
        let value = value.filter(|v| v.is_finite() && *v >= 0.);
        let ceiling = scale.max(value.unwrap_or_default()).max(1.);
        let target = value.unwrap_or_default() / ceiling;

        Self {
            base: WidgetBase::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH),
            bounds: Rect::default(),
            children: vec![],
            fonts: f.clone(),
            title: title.to_owned(),
            unit,
            value,
            ceiling,
            position,
            target,
            motion: if value.is_some() { motion } else { Motion::Off },
        }
    }
}

// Both gauges share a seamless diagonal weave. Fade it out under the
// numerals and reuse the same texture while the pointer moves.
const SIDE: u32 = 384;
fn weave() -> &'static std::sync::Arc<Vec<u8>> {
    use std::sync::{Arc, OnceLock};
    static FACE: OnceLock<Arc<Vec<u8>>> = OnceLock::new();
    FACE.get_or_init(|| {
        let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
        for row in 0..SIDE {
            for col in 0..SIDE {
                let u = (2 * col + 1) as f32 / SIDE as f32 - 1.;
                let v = (2 * row + 1) as f32 / SIDE as f32 - 1.;
                let fade = ((1. - u * u - v * v) * 3.).clamp(0., 1.);
                let rib = |n: u32| match n % 14 {
                    0 | 1 => 80.,
                    2 | 13 => 38.,
                    _ => 0.,
                };
                let alpha = (rib(row + col) + rib(row.abs_diff(col))) * fade;
                pixels.extend_from_slice(&[8, 11, 15, alpha as u8]);
            }
        }
        Arc::new(pixels)
    })
}

fn disc(ctx: &mut dyn DrawCtx, x: f64, y: f64, r: f64, color: Color) {
    ctx.set_fill_color(color);
    ctx.begin_path();
    ctx.circle(x, y, r);
    ctx.fill();
}
fn text(
    ctx: &mut dyn DrawCtx,
    x: f64,
    y: f64,
    size: f64,
    max_width: f64,
    color: Color,
    value: &str,
) {
    ctx.set_font_size(size);
    ctx.set_fill_color(color);
    if let Some(mut m) = ctx.measure_text(value) {
        if m.width > max_width {
            ctx.set_font_size(size * max_width / m.width);
            let Some(fitted) = ctx.measure_text(value) else {
                return;
            };
            m = fitted;
        }
        ctx.fill_text(value, x - m.width / 2., y + m.centered_baseline_y(0.));
    }
}
/// Keep hundredths and the decimal point fixed as the number changes.
/// Use regular fitted text when individual dots would merge at small sizes.
fn matrix_reading(ctx: &mut dyn DrawCtx, x: f64, y: f64, r: f64, value: &str, cyan: Color) -> bool {
    let columns = value.len().max(7);
    let pitch = r * 0.76 / (6 * columns - 4) as f64;
    if pitch < 1.7 {
        return false;
    }
    let left = x - (6 * columns - 5) as f64 * pitch / 2.;
    let mut centers = Vec::with_capacity(columns * 35);
    for lit in [false, true] {
        centers.clear();
        let mut start = left;
        for i in 0..columns {
            let c = i
                .checked_sub(columns - value.len())
                .map_or(b' ', |j| value.as_bytes()[j]);
            let decimal = c == b'.';
            for (col, bits) in super::display::glyph(c).into_iter().enumerate() {
                if decimal && col >= 2 {
                    break;
                }
                for row in 0..7 {
                    let on = if decimal {
                        row >= 5
                    } else {
                        bits & (1 << row) != 0
                    };
                    if on == lit {
                        centers.push((start + col as f64 * pitch, y + (3 - row) as f64 * pitch));
                    }
                }
            }
            start += pitch * if decimal { 3. } else { 6. };
        }
        ctx.set_fill_color(if lit { cyan } else { cyan.with_alpha(0.105) });
        ctx.fill_disjoint_circles(&centers, pitch * 0.43);
    }
    true
}

impl Widget for Gauge {
    fn type_name(&self) -> &'static str {
        "Gauge"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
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
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn layout(&mut self, available: Size) -> Size {
        available
    }
    fn needs_draw(&self) -> bool {
        self.next_draw_deadline().is_some_and(|t| clock::now() >= t)
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        if self.bounds.width.min(self.bounds.height) < 50. {
            return None;
        }
        self.position.deadline(self.target, self.motion)
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let (x, y) = (self.bounds.width / 2., self.bounds.height / 2.);
        // Narrow panels have spare vertical room. Move the title and unit
        // off the dial so neither shrinks with the tick labels.
        let outside = x < 110. && y >= 80.;
        let r = if outside {
            (x - 5.).min(y - 20.)
        } else {
            x.min(y) - 5.
        };
        if r < 20. {
            return;
        }
        let tick = Color::rgb(0.85, 0.93, 0.94);
        let cyan = Color::rgb(0.25, 0.91, 1.);
        let black = Color::rgb(0.03, 0.045, 0.06);
        disc(ctx, x, y - 2., r + 1., black.with_alpha(0.3));
        if ctx.supports_fill_radial_gradient() {
            ctx.set_fill_radial_gradient(RadialGradientPaint::centered(
                x,
                y,
                r,
                &[
                    (0., Color::rgb(0.12, 0.19, 0.20)),
                    (0.88, Color::rgb(0.045, 0.075, 0.095)),
                    (0.92, black),
                    (0.933, Color::rgb(0.59, 0.66, 0.69)),
                    (0.95, Color::rgb(0.16, 0.20, 0.23)),
                    (0.98, Color::rgb(0.69, 0.74, 0.76)),
                    (1., black),
                ],
            ));
            ctx.begin_path();
            ctx.circle(x, y, r);
            ctx.fill();
        } else {
            disc(ctx, x, y, r, black);
        }
        if r >= 105. {
            let d = 0.75 * r;
            ctx.draw_image_rgba_arc(weave(), SIDE, SIDE, x - d, y - d, 2. * d, 2. * d);
        }
        ctx.set_font(self.fonts.ui.clone());
        let radial = |level: f64, d: f64| {
            let a = (225. - level * 270.).to_radians();
            (x + r * d * a.cos(), y + r * d * a.sin())
        };
        let progress = self.position.advance(self.target, self.motion);
        // A continuous rim follows the pointer between graduations.
        // Keep the final vertex at the exact needle angle on every frame.
        if self.value.is_some() && progress > 0. {
            let steps = (progress * 144.).ceil() as usize;
            for (width, alpha) in [(0.047, 0.10), (0.015, 0.88)] {
                ctx.set_stroke_color(cyan.with_alpha(alpha));
                ctx.set_line_width((r * width).max(1.));
                ctx.begin_path();
                let (sx, sy) = radial(0., 0.897);
                ctx.move_to(sx, sy);
                for i in 1..=steps {
                    let (px, py) = radial(progress * i as f64 / steps as f64, 0.897);
                    ctx.line_to(px, py);
                }
                ctx.stroke();
            }
        }
        for i in 0..=50 {
            let pct = i as f64 / 50.;
            let major = i % 5 == 0;
            let (a, b) = radial(pct, 0.87);
            let (c, d) = radial(pct, if major { 0.765 } else { 0.82 });
            ctx.set_line_width(if major { 2. } else { 1. });
            let brightness = if self.value.is_some() {
                ((progress - pct) * 50. + 1.).clamp(0., 1.) as f32
            } else {
                0.
            };
            let unlit = tick.with_alpha(if major { 0.94 } else { 0.56 });
            ctx.set_stroke_color(unlit.lerp(cyan, brightness));
            ctx.begin_path();
            ctx.move_to(a, b);
            ctx.line_to(c, d);
            ctx.stroke();
            if i % 10 == 0 {
                let inset = if r < 105. { 0.055 } else { 0.028 };
                let (tx, ty) = radial(pct.clamp(inset, 1. - inset), 0.677);
                let value = pct * self.ceiling;
                let label = if value >= 1000. {
                    format!("{:.1}k", value / 1000.)
                } else {
                    format!("{value:.0}")
                };
                text(ctx, tx, ty, (r * 0.088).max(9.), r * 0.30, tick, &label);
            }
        }
        // Leave a clear band for the numbers. The rim index and the tapered
        // hand share the same angle, even halfway through a scale change.
        let (tx, ty) = radial(progress, 0.535);
        let (sx, sy) = radial(progress, -0.14);
        let (dx, dy) = ((ty - y) / 0.535, (x - tx) / 0.535);
        let red = Color::rgb(1., 0.29, 0.16);
        for (offset, color) in [(-0.022 * r, black.with_alpha(0.65)), (0., red)] {
            ctx.set_fill_color(color);
            ctx.begin_path();
            ctx.move_to(sx + dx * 0.021, sy + dy * 0.021 + offset);
            ctx.line_to(tx + dx * 0.007, ty + dy * 0.007 + offset);
            ctx.line_to(tx - dx * 0.007, ty - dy * 0.007 + offset);
            ctx.line_to(sx - dx * 0.021, sy - dy * 0.021 + offset);
            ctx.close_path();
            ctx.fill();
        }
        let (tip_x, tip_y) = radial(progress, 0.885);
        let (base_x, base_y) = radial(progress, 0.79);
        ctx.set_fill_color(red);
        ctx.begin_path();
        ctx.move_to(tip_x, tip_y);
        ctx.line_to(base_x + dx * 0.032, base_y + dy * 0.032);
        ctx.line_to(base_x - dx * 0.032, base_y - dy * 0.032);
        ctx.close_path();
        ctx.fill();
        disc(ctx, x, y, r * 0.09, black);
        disc(ctx, x, y, r * 0.062, tick);
        disc(ctx, x, y, r * 0.041, black);
        ctx.set_fill_color(black);
        ctx.begin_path();
        ctx.rounded_rect(x - r * 0.42, y - r * 0.60, r * 0.84, r * 0.36, 4.);
        ctx.fill();
        if outside {
            let ink = agg_gui::current_visuals().text_color;
            text(ctx, x, y + r + 12., 12., 2. * x - 4., ink, &self.title);
            text(ctx, x, y - r - 12., 12., 2. * x - 4., ink, self.unit);
        } else {
            text(
                ctx,
                x,
                y - r * 0.325,
                r * 0.091,
                r * 0.74,
                tick,
                &self.title,
            );
            text(ctx, x, y - r * 0.70, r * 0.09, r * 1.1, cyan, self.unit);
        }
        let value = self.value.map_or("—".into(), |v| format!("{v:.2}"));
        let center = y - r * if outside { 0.42 } else { 0.495 };
        if self.value.is_none() || !matrix_reading(ctx, x, center, r, &value, cyan) {
            let size = if outside { 15. } else { r * 0.148 };
            text(ctx, x, center, size, r * 0.76, cyan, &value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::{clock, Framebuffer, GfxCtx};
    #[test]
    fn instruments_wait_between_frames_and_wake_when_due() {
        use super::super::Display;
        use crate::theme::Channel;
        use std::time::Duration;
        let _clock = clock::scoped_virtual(None);
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let mut fb = Framebuffer::new(300, 300);
        for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120, Motion::Off] {
            let start = clock::now();
            let mut widgets: Vec<Box<dyn Widget>> = vec![
                Box::new(Gauge::new(
                    &fonts,
                    "READ",
                    "MB/s",
                    Some(20.),
                    100.,
                    Needle::default(),
                    mode,
                )),
                Box::new(Display::progress(
                    Channel::Disk,
                    0.5,
                    Needle::default(),
                    mode,
                )),
                Box::new(Display::activity(start, mode)),
                Box::new(
                    Display::meter(Channel::Cpu, crate::Reading::Value(60.), false).from_level(
                        crate::Reading::Value(20.),
                        mode,
                        Some(start),
                    ),
                ),
            ];
            for w in &mut widgets {
                w.set_bounds(Rect::new(0., 0., 300., 300.));
                w.paint(&mut GfxCtx::new(&mut fb));
                assert!(!w.needs_draw(), "{} polls immediately", w.type_name());
                if mode == Motion::Off {
                    assert!(w.next_draw_deadline().is_none());
                } else {
                    assert_eq!(
                        w.next_draw_deadline(),
                        Some(start + Duration::from_secs_f64(1. / mode.fps() as f64))
                    );
                }
            }
            if mode != Motion::Off {
                let interval = Duration::from_secs_f64(1. / mode.fps() as f64);
                clock::advance(interval - Duration::from_nanos(1));
                assert!(widgets.iter().all(|w| !w.needs_draw()));
                clock::advance(Duration::from_nanos(1));
                for w in &mut widgets {
                    assert!(w.needs_draw(), "{} missed deadline", w.type_name());
                    w.paint(&mut GfxCtx::new(&mut fb));
                    assert!(!w.needs_draw());
                    assert!(w.next_draw_deadline().unwrap() > clock::now());
                }
            }
        }
    }

    #[test]
    fn scale_numerals_stay_legible_as_the_pointer_crosses() {
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let paint = |value| {
            let mut dial = Gauge::new(
                &fonts,
                "READ",
                "MB/s",
                Some(value),
                1000.,
                Needle::default(),
                Motion::Off,
            );
            let mut fb = Framebuffer::new(300, 300);
            dial.set_bounds(Rect::new(0., 0., 300., 300.));
            dial.paint(&mut GfxCtx::new(&mut fb));
            fb.pixels().to_vec()
        };
        let parked = paint(0.);
        for value in [200., 400., 600., 800.] {
            let moving = paint(value);
            let mut count = 0;
            for (i, pixel) in parked.as_chunks::<4>().0.iter().enumerate() {
                let radius = (i as f64 % 300. - 149.5).hypot((i / 300) as f64 - 149.5);
                if (88. ..108.).contains(&radius) && pixel[..3].iter().all(|&c| c > 160) {
                    count += 1;
                    assert!(
                        moving[4 * i..4 * i + 3].iter().all(|&c| c > 155),
                        "covered scale mark at {value}"
                    );
                }
            }
            assert!(count > 40);
        }
    }

    #[test]
    fn translated_title_fits_inside_the_display() {
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let draw = |title| {
            let mut dial = Gauge::new(
                &fonts,
                title,
                "GB/s",
                Some(85.),
                100.,
                Needle::default(),
                Motion::Off,
            );
            let mut fb = Framebuffer::new(300, 300);
            dial.set_bounds(Rect::new(0., 0., 300., 300.));
            dial.paint(&mut GfxCtx::new(&mut fb));
            fb.pixels().to_vec()
        };
        let blank = draw("");
        let named = draw("SEGUNDA PASADA");
        assert!(blank != named);
        for (i, (a, b)) in blank.iter().zip(named).enumerate() {
            if *a != b {
                assert!((95..205).contains(&(i / 4 % 300)));
            }
        }
    }

    #[test]
    fn needle_never_covers_the_dial_title() {
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let draw = |title, value| {
            let mut dial = Gauge::new(
                &fonts,
                title,
                "MB/s",
                Some(value),
                100.,
                Needle::default(),
                Motion::Off,
            );
            let mut fb = Framebuffer::new(300, 300);
            dial.set_bounds(Rect::new(0., 0., 300., 300.));
            dial.paint(&mut GfxCtx::new(&mut fb));
            fb.pixels().to_vec()
        };
        // Locate the actual glyphs so the test follows the title at any position.
        let blank = draw("", 0.);
        let named = draw("AVERAGE", 0.);
        let ink: Vec<_> = named
            .iter()
            .zip(&blank)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i))
            .collect();
        assert!(!ink.is_empty());
        for value in [25., 50., 75., 100.] {
            let pixels = draw("AVERAGE", value);
            for &i in &ink {
                assert_eq!(pixels[i], named[i]);
            }
        }
    }

    #[test]
    fn a_blank_readout_parks_the_needle_immediately() {
        let _time = clock::scoped_virtual(None);
        let fonts = crate::install_theme_and_fonts(1.).unwrap();
        let position = Needle::default();
        position.advance(0.8, Motion::Off);
        let mut dial = Gauge::new(
            &fonts,
            "READ",
            "MB/s",
            None,
            1000.,
            position.clone(),
            Motion::Fps60,
        );
        dial.set_bounds(Rect::new(0., 0., 200., 200.));
        let mut fb = Framebuffer::new(200, 200);
        dial.paint(&mut GfxCtx::new(&mut fb));
        assert_eq!(position.get(), 0.);
        assert!(!dial.needs_draw());
    }
    #[test]
    fn late_frames_preserve_the_next_deadline() {
        use std::time::Duration;
        let _t = clock::scoped_virtual(None);
        let needle = Needle::default();
        needle.advance(1., Motion::Fps60);
        clock::advance(Duration::from_millis(21));
        let first = needle.advance(1., Motion::Fps60);
        clock::advance(Duration::from_millis(13));
        assert!(needle.advance(1., Motion::Fps60) > first);
        assert_eq!(needle.advance(0.4, Motion::Off), 0.4);
    }

    #[test]
    fn a_stream_of_updates_advances_the_pointer() {
        let _t = clock::scoped_virtual(None);
        let f = crate::install_theme_and_fonts(1.).unwrap();
        let position = Needle::default();
        let mut fb = Framebuffer::new(200, 200);
        for n in 0..10 {
            let mut gauge = Gauge::new(
                &f,
                "AVERAGE",
                "GB/s",
                Some(40. + n as f64),
                100.,
                position.clone(),
                Motion::Fps60,
            );
            gauge.set_bounds(Rect::new(0., 0., 200., 200.));
            gauge.paint(&mut GfxCtx::new(&mut fb));
            clock::advance(std::time::Duration::from_millis(22));
        }
        assert!(position.get() > 0.2);
    }
}
