//! The navigation bar owns both the highlight and the programmatic scroll.
//! Buttons and preferences stay mounted as the viewport moves.
use super::*;
use crate::ui::instruments::transition::Transition;
use agg_gui::{DrawCtx, Event, EventResult, Rect, ScrollView, Size};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const GAP: f64 = 12.;
const PAD: f64 = 14.;
pub(super) const WIDTH: f64 = 780.;
const HEIGHT: f64 = 40.;
const TAB_FONT: f64 = 13.;
const TAB_GAP: f64 = 4.;
const PREVIEW: f64 = 126.;
const FRAME: &str = "settings-preview-frame";
pub(super) struct Section {
    pub name: &'static str,
    pub icon: char,
    pub height: f64,
    pub heading: View,
    pub body: FlexColumn,
}

/// Keep storage and desktop diagnostics on the same margins as the cards.
pub(super) fn notice(f: &Fonts, message: String) -> View {
    let accent = current_visuals().accent;
    let line = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(
            label(f, fa::INFO_CIRCLE.to_string(), 15.).with_color(accent),
        ))
        .add_flex(
            Box::new(
                label(f, &message, 13.)
                    .with_name("settings-error")
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(message),
            ),
            1.,
        );
    let banner = Container::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .with_corner_radius(8.)
        .with_background(accent.with_alpha(0.10))
        .with_border(accent.with_alpha(0.28), 1.)
        .with_padding(8.)
        .add(Box::new(line));
    fixed(
        46.,
        Box::new(
            column().add(Box::new(
                column()
                    .with_h_anchor(HAnchor::CENTER)
                    .with_max_size(Size::new(WIDTH, 46.))
                    .with_inner_padding(agg_gui::Insets::from_sides(PAD, PAD, 8., 0.))
                    .add_flex(Box::new(banner), 1.),
            )),
        ),
    )
}

struct Stop {
    name: &'static str,
    icon: char,
    top: f64,
}

pub(super) fn build(
    controls: Controls,
    f: &Fonts,
    groups: Vec<Section>,
    floating: bool,
    navigation: Navigation,
) -> View {
    let mut stops = Vec::new();
    let mut body = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_padding(PAD)
        .with_gap(GAP);
    let extra = navigation.0.borrow().extra;
    let mut top = 0.;
    for (i, group) in groups.into_iter().enumerate() {
        stops.push(Stop {
            name: group.name,
            icon: group.icon,
            top,
        });
        if group.name == "Graphs" {
            let mut frame = fixed(
                PREVIEW + extra,
                navigation.preview().chart(&controls.state, f),
            );
            frame.set_name(Some(FRAME.into()));
            body = body.add(frame);
            top += PREVIEW + extra + GAP;
        }
        let card = navigation.card(i, group.body);
        let section = column().with_gap(6.).add(group.heading).add_flex(card, 1.);
        body = body.add(fixed(group.height, Box::new(section)));
        top += group.height + GAP;
    }
    let content: View = if floating {
        Box::new(body)
    } else {
        Box::new(
            FlexColumn::new()
                .with_h_anchor(HAnchor::STRETCH)
                .add(Box::new(
                    body.with_h_anchor(HAnchor::CENTER)
                        .with_max_size(Size::new(WIDTH, f64::MAX)),
                )),
        )
    };
    let offset = {
        let mut position = navigation.0.borrow_mut();
        if position.highlights.is_empty() {
            let saved = controls.state.settings_location(floating);
            if let Some(index) = stops.iter().position(|s| s.name == saved.section) {
                position.active = index;
                position.pinned = true;
            }
            position.preview.restore(floating, saved);
        }
        position.offset.clone()
    };
    let scroll = ScrollView::new(content)
        .vertical(true)
        .horizontal(false)
        .with_offset_cell(offset)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
    // Measure once per localized panel, including room for the focus ring.
    let tab_widths = stops
        .iter()
        .map(|stop| {
            agg_gui::measure_text_metrics(&f.ui, f.tr(stop.name), TAB_FONT)
                .width
                .ceil()
                + 10.
                + TAB_GAP
        })
        .collect();
    Box::new(Panel {
        tab_widths,
        controls,
        floating,
        fonts: f.clone(),
        bounds: Rect::default(),
        stops,
        content_height: top - GAP + 2. * PAD,
        navigation,
        icons: false,
        children: vec![Box::new(scroll)],
    })
}

// Owned by the root, separately for page and window. Keep the sample clock
// and the exact progress of the transition when replacing localized widgets.
#[derive(Clone, Default)]
pub(in crate::ui) struct Navigation(Rc<RefCell<Position>>);

impl Navigation {
    pub(super) fn meters(&self) -> meter::Previews {
        self.0.borrow().meters.clone()
    }

    pub(super) fn preview(&self) -> preview::Preview {
        self.0.borrow().preview.clone()
    }

    // The last few sections often share a scroll offset. Highlight the actual
    // destination under the controls so the border never intercepts input.
    fn card(&self, index: usize, body: FlexColumn) -> View {
        let accent = current_visuals().accent;
        let position = self.0.clone();
        focus_card(
            body,
            accent.with_alpha(0.055),
            accent.with_alpha(0.6),
            move || {
                let p = position.borrow();
                p.highlights.get(index).map_or(0., |h| h.level)
            },
        )
    }
}

struct Highlight {
    level: f64,
    start: f64,
}

struct Panel {
    floating: bool,
    controls: Controls,
    fonts: Fonts,
    bounds: Rect,
    stops: Vec<Stop>,
    tab_widths: Vec<f64>,
    content_height: f64,
    navigation: Navigation,
    icons: bool,
    children: Vec<View>,
}

struct Jump {
    index: usize,
    start: web_time::Instant,
    offset: f64,
}

#[derive(Default)]
struct Position {
    pending: Option<Jump>,
    preview: preview::Preview,
    meters: meter::Previews,
    offset: Rc<Cell<f64>>,
    expected: f64,
    extra: f64,
    limit: f64,
    pinned: bool,
    highlights: Vec<Highlight>,
    active: usize,
    scroll_start: f64,
    rebased_at: f64,
    progress: f64,
    slide: Option<Transition>,
}
impl Position {
    // The card crossfade already contains every interrupted jump. Blend
    // the current button bounds with those weights so both edges follow
    // the same easing even across a resize or a third destination.
    fn indicator(&self, tabs: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
        self.highlights
            .iter()
            .zip(tabs)
            .fold((0., 0.), |(x, w), (h, (left, width))| {
                (x + h.level * left, w + h.level * width)
            })
    }

    #[cfg(test)]
    fn position(&self) -> f64 {
        self.indicator((0..).map(|i| (i as f64, 1.))).0
    }

    // The controls can be replaced by a theme or language change before
    // layout. Keep the latest destination and its input time with the scroll.
    fn request(&mut self, index: usize) {
        let offset = self.offset.get();
        if self
            .pending
            .as_ref()
            .is_none_or(|jump| jump.index != index || jump.offset != offset)
        {
            self.pending = Some(Jump {
                index,
                start: agg_gui::clock::now(),
                offset,
            });
        }
        agg_gui::animation::request_draw();
    }

    // One eased fraction drives the scroll, underline and every visible fade.
    // Retarget from the last painted positions, including a third jump mid-fade.
    fn select(&mut self, index: usize, distance: f64, mode: Motion, start: web_time::Instant) {
        self.active = index;
        self.scroll_start = self.offset.get();
        self.rebased_at = 0.;
        self.progress = 0.;
        for h in &mut self.highlights {
            h.start = h.level;
        }
        let remaining = if self.slide.is_some() {
            1. - self.highlights[index].level
        } else {
            1.
        };
        self.slide = Some(Transition::section(distance, remaining, mode, start));
    }
    fn advance(&mut self, stops: &[Stop], limit: f64, mode: Motion) {
        if self.highlights.len() != stops.len() {
            self.highlights = (0..stops.len())
                .map(|i| Highlight {
                    level: f64::from(i == self.active),
                    start: 0.,
                })
                .collect();
        }
        let current = self.offset.get();
        let previous_limit = self.limit;
        self.limit = limit;
        if self.active >= stops.len() {
            self.select(0, 0., mode, agg_gui::clock::now());
            self.pinned = false;
        }
        // Repeated clicks on the pinned section keep the original deadline.
        let moved = (self.expected - current).abs() > 0.01;
        // An intervening wheel or thumb drag updates the shared offset
        // immediately, even when both inputs land before the next layout.
        if let Some(jump) = self.pending.take().filter(|jump| {
            jump.offset == current
                && jump.index < stops.len()
                && (!self.pinned || moved || jump.index != self.active)
        }) {
            self.pinned = true;
            let target = stops[jump.index].top.min(limit);
            self.select(jump.index, target - current, mode, jump.start);
        } else if moved {
            // Wheel, thumb drag or keyboard navigation wins over a section jump.
            self.pinned = false;
            let index = if limit > 0. && current >= limit - 1. {
                stops.len() - 1
            } else {
                stops
                    .iter()
                    .rposition(|s| s.top <= current + 32.)
                    .unwrap_or(0)
            };
            if index != self.active {
                self.select(index, 0., mode, agg_gui::clock::now());
            }
        } else if self.pinned && self.slide.is_none() {
            // A taller plot can move a stop even if the scroll limit is unchanged.
            self.offset.set(stops[self.active].top.round().min(limit));
        }
        if let Some(slide) = &mut self.slide {
            let t = slide.tick_with_motion(mode);
            let mix = |start: f64, end: f64| start * (1. - t) + end * t;
            if self.pinned {
                let target = stops[self.active].top.min(limit);
                // A large change to the destination must not replay the elapsed
                // part of the slide at the new scale. Anchor the remaining ease
                // to the last painted pixel. Single-pixel adjustments can track
                // the underline directly without accumulating rounding errors.
                let old_target = stops[self.active].top.min(previous_limit);
                if (target - old_target).abs() > 1. {
                    self.scroll_start = current.min(limit);
                    self.rebased_at = self.progress;
                }
                let progress = (t - self.rebased_at) / (1. - self.rebased_at);
                let offset = self.scroll_start + (target - self.scroll_start) * progress;
                if offset > limit {
                    self.scroll_start = limit;
                    self.rebased_at = t;
                }
                self.offset.set(offset.round().min(limit));
                self.progress = t;
            }
            for (i, h) in self.highlights.iter_mut().enumerate() {
                h.level = mix(h.start, f64::from(i == self.active));
            }
            if t >= 1. {
                self.slide = None;
            }
        }
        self.expected = self.offset.get();
    }
}
impl Panel {
    // Reserve the compact Graphs card and margins first. Grow only the plot,
    // leaving the device selector, cursor and live transition mounted.
    fn size_preview(&mut self, height: f64) {
        let extra = (height - 575.).clamp(0., 80.).floor();
        let mut p = self.navigation.0.borrow_mut();
        let delta = extra - p.extra;
        if delta == 0. {
            return;
        }
        let Some(index) = self.stops.iter().position(|s| s.name == "Graphs") else {
            return;
        };
        let Some(frame) = agg_gui::widget::find_widget_by_id_mut(self.children[0].as_mut(), FRAME)
            .and_then(|w| w.as_any_mut())
            .and_then(|w| w.downcast_mut::<agg_gui::SizedBox>())
        else {
            return;
        };
        frame.height = Some(PREVIEW + extra);
        self.content_height += delta;
        for stop in &mut self.stops[index + 1..] {
            stop.top += delta;
        }
        // Keep the rows below the preview anchored on the way back too,
        // until the top of the viewport reaches the preview itself.
        let current = p.offset.get();
        let below = current >= self.stops[index].top + PREVIEW + p.extra;
        if (p.pinned && p.slide.is_some() && (p.active > index || below)) || (!p.pinned && below) {
            let offset = (current + delta).max(0.);
            p.offset.set(offset);
            p.expected += offset - current;
            if let Some(jump) = &mut p.pending {
                jump.offset += offset - current;
            }
            p.scroll_start = offset;
            p.rebased_at = p.progress;
        }
        p.extra = extra;
    }

    fn motion_deadline(&self) -> Option<web_time::Instant> {
        // A device change fades the preview without moving the section
        // or resource tabs. Keep the panel live even between samples.
        let position = self.navigation.0.borrow();
        let scroll = position.slide.as_ref().and_then(Transition::deadline);
        scroll
            .into_iter()
            .chain(position.preview.deadline())
            .chain(self.controls.meter_deadline())
            .min()
    }

    fn buttons(&mut self, icons: bool) {
        if self.icons == icons && self.children.len() > 1 {
            return;
        }
        self.icons = icons;
        self.children.truncate(1);
        self.children
            .extend(self.stops.iter().enumerate().map(|(i, stop)| {
                let position = self.navigation.0.clone();
                let title = self.fonts.tr(stop.name);
                let text = if icons {
                    stop.icon.to_string()
                } else {
                    title.to_string()
                };
                Box::new(
                    Button::new(text, self.fonts.ui.clone())
                        .with_ghost()
                        .with_compact()
                        .with_active_fn(|| false)
                        .with_font_size(if icons { 16. } else { TAB_FONT })
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_name(format!("jump-{}", stop.name.to_ascii_lowercase()))
                        .with_tooltip(title)
                        .on_click(move || {
                            position.borrow_mut().request(i);
                        }),
                ) as View
            }));
    }
    fn track(&self, w: f64) -> (f64, f64) {
        let span = (w.min(WIDTH) - 2. * PAD).max(0.);
        ((w - span) / 2., span)
    }
}

fn menu_open(widget: &dyn Widget) -> bool {
    widget.is_visible()
        && (widget
            .as_any()
            .and_then(|w| w.downcast_ref::<ComboBox>())
            .is_some_and(ComboBox::is_open)
            || widget.children().iter().any(|c| menu_open(c.as_ref())))
}

impl Widget for Panel {
    fn type_name(&self) -> &'static str {
        "SettingsNavigation"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::STRETCH
    }
    fn needs_draw(&self) -> bool {
        self.motion_deadline()
            .is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children.iter().any(|c| c.needs_draw())
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(self.motion_deadline(), &self.children)
    }
    fn layout(&mut self, size: Size) -> Size {
        let height = (size.height - HEIGHT).max(0.);
        self.size_preview(height);
        let limit = (self.content_height - height).max(0.);
        self.controls.sync();
        self.navigation
            .preview()
            .advance(&self.controls.state, size.width, || menu_open(self));
        let mut position = self.navigation.0.borrow_mut();
        let previous = position.active;
        position.advance(&self.stops, limit, self.controls.state.settings().motion);
        if previous != position.active {
            let name = self.stops[position.active].name;
            self.controls
                .state
                .remember_settings(self.floating, |loc| loc.section = name.into());
        }
        drop(position);
        self.children[0].layout(Size::new(size.width, height));
        self.children[0].set_bounds(Rect::new(0., 0., size.width, height));
        let (mut x, span) = self.track(size.width);
        let minimum = self.tab_widths.iter().sum::<f64>();
        let widest = self.tab_widths.iter().copied().fold(0., f64::max);
        let count = self.stops.len() as f64;
        self.buttons(span < minimum);
        // Start with equal targets on a wide bar. As space runs out,
        // shrink shorter titles first and keep the longest fully legible.
        let equal = span / count;
        let scale = if self.icons || equal >= widest {
            0.
        } else {
            (widest * count - span) / (widest * count - minimum)
        };
        for (button, &min) in self.children[1..].iter_mut().zip(&self.tab_widths) {
            let step = equal + (min - minimum / count) * scale;
            let measured = button.layout(Size::new((step - TAB_GAP).max(0.), HEIGHT));
            button.set_bounds(Rect::new(
                x + TAB_GAP / 2.,
                height + (HEIGHT - measured.height) / 2.,
                measured.width,
                measured.height,
            ));
            x += step;
        }
        size
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let (x, span) = self.track(self.bounds.width);
        let (left, width) = self
            .navigation
            .0
            .borrow()
            .indicator(self.children[1..].iter().map(|b| {
                let r = b.bounds();
                (r.x, r.width)
            }));
        if width < 13. {
            return;
        }
        let v = ctx.visuals();
        let (accent, line) = (v.accent, v.separator);
        ctx.save();
        ctx.translate(0., (self.bounds.height - HEIGHT).max(0.));
        ctx.begin_path();
        ctx.rect(x, 0., span, 1.);
        ctx.set_fill_color(line);
        ctx.fill();
        ctx.begin_path();
        ctx.rounded_rect(left, 6., width, 28., 7.);
        ctx.set_fill_color(accent.with_alpha(0.16));
        ctx.fill();
        ctx.begin_path();
        ctx.rounded_rect(left + 6., 0., width - 12., 2.5, 1.25);
        ctx.set_fill_color(accent);
        ctx.fill();
        ctx.restore();
    }
    fn on_unconsumed_key(&mut self, key: &agg_gui::Key, mods: agg_gui::Modifiers) -> EventResult {
        use agg_gui::Key;
        let state = &self.controls.state;
        // A closing window remains in the tree until its last fade frame.
        if self.floating != state.settings_window().get() || mods != Default::default() {
            return EventResult::Ignored;
        }
        let active = {
            let p = self.navigation.0.borrow();
            p.pending.as_ref().map_or(p.active, |jump| jump.index)
        };
        let last = self.stops.len() - 1;
        let next = match key {
            Key::PageUp => active.saturating_sub(1),
            Key::PageDown => (active + 1).min(last),
            Key::Home => 0,
            Key::End => last,
            Key::Escape => {
                state.dismiss_settings();
                return EventResult::Consumed;
            }
            _ => return EventResult::Ignored,
        };
        // Keep an open drop-down anchored to its control until dismissed.
        if !menu_open(self) {
            agg_gui::focus::request_blur();
            self.navigation.0.borrow_mut().request(next);
        }
        EventResult::Consumed
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn shared_scroll_destination_crossfades_without_jumping_or_losing_the_selection() {
        let _time = agg_gui::clock::scoped_virtual(None);
        let stops = ["Appearance", "Window", "About"].map(|name| Stop {
            name,
            icon: fa::INFO_CIRCLE,
            top: if name == "Appearance" { 0. } else { 500. },
        });
        let mut p = Position::default();
        p.request(1);
        p.advance(&stops, 400., Motion::Off);
        assert_eq!(p.highlights[1].level, 1.);
        p.request(2);
        p.advance(&stops, 400., Motion::Fps60);
        agg_gui::clock::advance(Duration::from_millis(70));
        p.advance(&stops, 400., Motion::Fps60);
        let mid = p.highlights[2].level;
        assert!(mid > 0. && mid < 1.);
        assert!((p.highlights[1].level + mid - 1.).abs() < 1e-6);
        p.request(1);
        p.advance(&stops, 400., Motion::Fps60);
        assert_eq!(p.highlights[2].level, mid);
        assert_eq!(p.offset.get(), 400.);
        p.advance(&stops, 400., Motion::Off);
        assert_eq!(p.highlights[1].level, 1.);
        assert_eq!(p.highlights[2].level, 0.);
        assert_eq!(p.position(), 1.);
        assert!(p.slide.is_none());
    }
    #[test]
    fn section_indicator_and_card_track_the_viewport_even_on_reversal() {
        let _time = agg_gui::clock::scoped_virtual(None);
        let stops = ["Appearance", "Desktop"].map(|name| Stop {
            name,
            icon: fa::INFO_CIRCLE,
            top: if name == "Appearance" { 0. } else { 930. },
        });
        let mut p = Position::default();
        for target in [1, 0] {
            p.request(target);
            p.advance(&stops, 1000., Motion::Fps120);
            agg_gui::clock::advance(Duration::from_millis(85));
            p.advance(&stops, 1000., Motion::Fps120);
            assert!(p.position() > 0. && p.position() < 1.);
            assert!((p.offset.get() - p.position() * 930.).abs() <= 1.);
            assert!((p.highlights[1].level - p.position()).abs() < 1e-6);
        }
    }

    #[test]
    fn short_reversals_settle_quickly_at_every_rate() {
        let _time = agg_gui::clock::scoped_virtual(None);
        for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
            for top in [0., 1200.] {
                let stops = ["Appearance", "Desktop"].map(|name| Stop {
                    name,
                    icon: fa::INFO_CIRCLE,
                    top: if name == "Appearance" { 0. } else { top },
                });
                let mut p = Position::default();
                p.request(1);
                p.advance(&stops, 1200., mode);
                agg_gui::clock::advance(Duration::from_millis(34));
                p.advance(&stops, 1200., mode);
                let before = (p.position(), p.offset.get());
                p.request(0);
                p.advance(&stops, 1200., mode);
                assert_eq!(before, (p.position(), p.offset.get()));
                agg_gui::clock::advance(Duration::from_millis(35));
                p.advance(&stops, 1200., mode);
                assert!(p.position() > 0. && p.position() < before.0);
                agg_gui::clock::advance(Duration::from_millis(115));
                p.advance(&stops, 1200., mode);
                assert!(
                    p.slide.is_none(),
                    "still moving at {mode:?}, distance {top}"
                );
                assert_eq!(
                    (p.position(), p.offset.get(), p.highlights[0].level),
                    (0., 0., 1.)
                );
            }
        }
    }

    #[test]
    fn resizing_during_a_return_to_appearance_never_scrolls_back_down() {
        let _time = agg_gui::clock::scoped_virtual(None);
        let stops = ["Appearance", "About"].map(|name| Stop {
            name,
            icon: fa::INFO_CIRCLE,
            top: if name == "Appearance" { 0. } else { 1200. },
        });
        for mode in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
            let mut p = Position::default();
            p.request(1);
            p.advance(&stops, 1200., Motion::Off);
            p.request(0);
            p.advance(&stops, 1200., mode);
            agg_gui::clock::advance(Duration::from_millis(68));
            p.advance(&stops, 680., mode);
            assert_eq!(p.offset.get(), 680.);
            p.advance(&stops, 1200., mode);
            assert_eq!(p.offset.get(), 680., "rebounded at {mode:?}");
            agg_gui::clock::advance(Duration::from_millis(34));
            p.advance(&stops, 1200., mode);
            assert!(p.offset.get() < 680. && p.offset.get() > 0.);
            agg_gui::clock::advance(Duration::from_millis(245));
            p.advance(&stops, 1200., mode);
            assert_eq!((p.offset.get(), p.position()), (0., 0.));
            assert!(p.slide.is_none());
        }
    }

    #[test]
    fn section_slide_keeps_its_deadline_during_resize_and_repeat_clicks() {
        let _time = agg_gui::clock::scoped_virtual(None);
        let stops = ["Appearance", "Desktop"].map(|name| Stop {
            name,
            icon: fa::INFO_CIRCLE,
            top: if name == "Appearance" { 0. } else { 930. },
        });
        for repeat in [false, true] {
            let mut p = Position::default();
            p.request(1);
            p.advance(&stops, 700., Motion::Fps60);
            for frame in 1..=20 {
                agg_gui::clock::advance(Duration::from_millis(17));
                let limit = if repeat { 700. } else { 700. + frame as f64 };
                if repeat {
                    p.request(1);
                }
                p.advance(&stops, limit, Motion::Fps60);
                assert!((p.offset.get() - limit * p.position()).abs() <= 0.5);
            }
            assert_eq!(p.position(), 1.);
            assert_eq!(p.highlights[1].level, 1.);
            assert!(p.slide.is_none());
        }
    }
}
