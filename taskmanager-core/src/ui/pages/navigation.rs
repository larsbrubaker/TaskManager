//! Sliding marker shared by Performance, System Info and Benchmarks. Keep its position
//! across sample-driven rebuilds without moving the clickable rows.
use super::*;
use crate::{settings::Motion, ui::instruments::transition::Transition};
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
pub(super) fn reveal(fade: &RefCell<Option<Transition>>, mode: Motion) -> f64 {
    let mut slot = fade.borrow_mut();
    let Some(t) = slot.as_mut() else { return 1. };
    let alpha = t.tick_with_motion(mode);
    if !t.is_animating() {
        *slot = None;
    }
    alpha
}

/// New content shares a running reveal. Rapid clicks can change the
/// contents immediately without flashing the panel back to half opacity.
#[derive(Default)]
pub(super) struct Reveal(Rc<RefCell<Option<Transition>>>);

impl Reveal {
    pub(super) fn wrap_at(
        &self,
        changed: bool,
        mode: Motion,
        content: View,
        input: Option<web_time::Instant>,
    ) -> View {
        self.wrap_live(changed, move || mode, content, input)
    }
    pub(super) fn wrap_live(
        &self,
        changed: bool,
        motion: impl Fn() -> Motion + 'static,
        content: View,
        input: Option<web_time::Instant>,
    ) -> View {
        let mode = motion();
        let start = input.unwrap_or_else(agg_gui::clock::now);
        if mode == Motion::Off {
            self.0.take();
        } else if changed && self.0.borrow().as_ref().is_none_or(|t| t.ended_by(start)) {
            self.0
                .replace(Some(Transition::navigation_at(0.56, 1., mode, start)));
        }
        if self.0.borrow().is_none() {
            return content;
        }
        let fade = self.0.clone();
        let vertical = content.v_anchor();
        Box::new(
            agg_gui::widgets::Opacity::from_fn(move || reveal(&fade, motion()), content)
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(vertical),
        )
    }
}

pub(super) enum RowStyle {
    Category(f64),
    Device(f64),
    Benchmark { preferred: f64 },
}

pub(super) fn list(
    mut children: Vec<View>,
    active: usize,
    step: RowStyle,
    slide: Rc<RefCell<Slide>>,
    mode: Motion,
    id: &str,
) -> View {
    children.push(Box::new(
        Container::new()
            .with_background(current_visuals().accent)
            .with_corner_radius(1.5)
            .with_name(id),
    ));
    Box::new(List {
        children,
        active,
        step,
        slide,
        mode,
        bounds: Rect::default(),
    })
}

#[derive(Default)]
pub(super) struct Slide {
    // The detail builder and list layout can run in either order.
    marker_input: Option<web_time::Instant>,
    detail_input: Option<web_time::Instant>,
    pub(super) position: f64,
    origin: f64,
    progress: f64,
    applying_scroll: bool,
    viewport: ScrollPosition,
    goal: Option<usize>,
    animation: Option<Transition>,
}
impl Slide {
    pub(super) fn changed(&mut self) {
        let now = agg_gui::clock::now();
        self.marker_input = Some(now);
        self.detail_input = Some(now);
    }
    pub(super) fn detail_start(&mut self) -> Option<web_time::Instant> {
        self.detail_input.take()
    }
    fn track(&mut self, goal: usize, mode: Motion, device_step: Option<f64>) -> f64 {
        if self.applying_scroll {
            return self.position;
        }
        let input = self.marker_input.take();
        let target = goal as f64;
        if self.goal.is_none() || mode == Motion::Off {
            self.position = target;
            self.progress = 1.;
            self.animation = None;
        } else if self.goal != Some(goal) {
            self.origin = self.position;
            let rows = (target - self.origin).abs();
            let start = input.unwrap_or_else(agg_gui::clock::now);
            // Adjacent selections respond immediately. Longer device jumps
            // build speed so the first frame doesn't skip entire cards.
            self.animation = Some(match device_step {
                Some(step) if rows > 1. => Transition::scroll_progress(rows * step, mode, start),
                _ => Transition::share_reveal(start, mode),
            });
        }
        self.goal = Some(goal);
        if let Some(a) = self.animation.as_mut() {
            self.progress = a.tick_with_motion(mode);
            self.position = self.origin + (target - self.origin) * self.progress;
            if !a.is_animating() {
                self.position = target;
                self.animation = None;
            }
        }
        self.position
    }
}
struct List {
    slide: Rc<RefCell<Slide>>,
    step: RowStyle,
    bounds: Rect,
    children: Vec<View>,
    active: usize,
    mode: Motion,
}
impl Widget for List {
    fn type_name(&self) -> &'static str {
        "NavigationRows"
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
    fn layout(&mut self, available: Size) -> Size {
        let Some((marker, rows)) = self.children.split_last_mut() else {
            return Size::default();
        };
        // Track the selection in row units so an in-flight slide stays
        // aligned when a fixed-height pane needs to tighten its spacing.
        let step = match self.step {
            RowStyle::Category(step) | RowStyle::Device(step) => step,
            RowStyle::Benchmark { preferred } => {
                preferred.min((available.height / rows.len().max(1) as f64).floor())
            }
        };
        let height = match self.step {
            RowStyle::Category(_) | RowStyle::Device(_) => step * rows.len() as f64,
            RowStyle::Benchmark { .. } => available.height,
        };
        // The device faces and the marker need the same position for this layout.
        let device_step = matches!(self.step, RowStyle::Device(_)).then_some(step);
        let pos = self
            .slide
            .borrow_mut()
            .track(self.active, self.mode, device_step);
        for (i, child) in rows.iter_mut().enumerate() {
            let size = Size::new(available.width, (step - 4.).max(0.));
            child.layout(size);
            child.set_bounds(Rect::new(
                0.,
                height - (i + 1) as f64 * step + 2.,
                size.width,
                size.height,
            ));
        }
        let bar = (step - 4.).clamp(0., 28.);
        marker.layout(Size::new(3., bar));
        marker.set_bounds(Rect::new(
            0.,
            height - (pos + 0.5) * step - bar * 0.5,
            3.,
            bar,
        ));
        Size::new(available.width, height)
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        // Device cards paint their own opaque faces. The two text lists
        // share a single selection plate behind the stationary hit targets.
        if matches!(self.step, RowStyle::Device(_)) {
            return;
        }
        if let [rows @ .., marker] = self.children.as_slice() {
            let Some(row) = rows.first() else {
                return;
            };
            let mark = marker.bounds();
            let h = row.bounds().height;
            let v = current_visuals();
            if matches!(self.step, RowStyle::Category(_)) {
                ctx.set_fill_color(v.window_fill);
                for item in rows {
                    let r = item.bounds();
                    ctx.begin_path();
                    ctx.rounded_rect(r.x, r.y, r.width, r.height, 7.);
                    ctx.fill();
                }
            }
            // On longer jumps, briefly preview the destination. Fade in
            // over the first row and out before the moving fill overlaps.
            let slide = self.slide.borrow();
            let travelled = (slide.position - slide.origin).abs();
            let remaining = (slide.position - self.active as f64).abs();
            // When a suite advances, acknowledge the running test immediately,
            // even without a click or pointer focus. The underline gives way
            // to the moving highlight as it enters the destination row.
            if matches!(self.step, RowStyle::Benchmark { .. }) && remaining > 0. {
                let r = rows[self.active].bounds();
                let opacity = remaining.min(1.) as f32;
                let thickness = (r.height * 0.2).min(7.);
                ctx.set_fill_color(v.accent.with_alpha(0.22 * opacity));
                ctx.begin_path();
                ctx.rounded_rect(r.x, r.y, r.width, thickness, thickness / 2.);
                ctx.fill();
            }
            let cue = travelled.min(remaining - 1.).clamp(0., 1.);
            if cue > 0. {
                let r = rows[self.active].bounds();
                ctx.set_fill_color(v.accent.with_alpha(0.09 * cue as f32));
                ctx.begin_path();
                ctx.rounded_rect(r.x, r.y, r.width, r.height, 7.);
                ctx.fill();
            }
            ctx.set_fill_color(v.accent.with_alpha(0.22));
            ctx.begin_path();
            ctx.rounded_rect(
                0.,
                mark.y + (mark.height - h) * 0.5,
                self.bounds.width,
                h,
                7.,
            );
            ctx.fill();
        }
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(
            self.slide
                .borrow()
                .animation
                .as_ref()
                .and_then(Transition::deadline),
            &self.children,
        )
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// Reveal the active device on entry and on resize. Samples and manual
/// scrolling do not move the viewport back to the selected row.
pub(super) fn scrolling(rows: View, slide: Rc<RefCell<Slide>>, step: f64) -> View {
    let offset = Rc::new(Cell::new(slide.borrow().viewport.painted));
    let limit = Rc::new(Cell::new(0.));
    let scroll = agg_gui::ScrollView::new(rows)
        .vertical(true)
        .horizontal(false)
        .with_offset_cell(offset.clone())
        .with_max_scroll_cell(limit.clone())
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
    Box::new(Viewport {
        children: vec![Box::new(scroll)],
        step,
        limit,
        offset,
        slide,
        bounds: Rect::default(),
    })
}
// The marker, scroll target and last visible offset belong to one jump.
// Keep them together when appearance changes replace the scroll widget.
#[derive(Default, Clone, Copy)]
struct ScrollPosition {
    last: Option<(usize, f64)>,
    reveal: Option<(f64, f64)>,
    painted: f64,
}
struct Viewport {
    slide: Rc<RefCell<Slide>>,
    children: Vec<View>,
    step: f64,
    limit: Rc<Cell<f64>>,
    offset: Rc<Cell<f64>>,
    bounds: Rect,
}
impl Widget for Viewport {
    fn type_name(&self) -> &'static str {
        "DeviceViewport"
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
    fn layout(&mut self, available: Size) -> Size {
        let child = &mut self.children[0];
        let size = child.layout(available);
        // The list sampled the marker during layout. Use the same fraction
        // for scrolling, even when a frame crosses a sampling deadline.
        let (goal, progress, mut viewport) = {
            let slide = self.slide.borrow();
            (slide.goal, slide.progress, slide.viewport)
        };
        if let Some(i) = goal {
            let key = (i, size.height);
            let current = self.offset.get();
            // The scroll view publishes wheel and thumb changes in the same
            // cell. Give manual input priority over an in-flight reveal.
            if current != viewport.painted {
                viewport.reveal = None;
            }
            let previous = viewport.last.replace(key);
            let mut offset = current;
            if previous != Some(key) {
                let top = i as f64 * self.step;
                // Leave the title and last reading outside both edge fades.
                // At the ends ScrollView removes the corresponding fade.
                let style = agg_gui::current_scroll_style();
                let slack = (size.height - self.step).max(0.);
                let margin = if style.fade_strength > 0. {
                    style.fade_size.max(0.).min(slack * 0.5)
                } else {
                    0.
                };
                let high = (top - margin).max(0.);
                let low = (top + margin - slack).max(0.).min(high);
                let target = current.clamp(low, high).min(self.limit.get());
                viewport.reveal = None;
                if previous.is_some_and(|(old, height)| old != i && height == size.height)
                    && progress < 1.
                    && current != target
                {
                    viewport.reveal = Some((current, target));
                } else {
                    offset = target;
                }
            }
            if let Some((start, target)) = viewport.reveal {
                offset = start + (target - start) * progress;
                if progress >= 1. {
                    viewport.reveal = None;
                }
            }
            if offset != self.offset.replace(offset) {
                // ScrollView reads its external offset at layout entry. This
                // second pass must not advance the marker to a newer frame.
                self.slide.borrow_mut().applying_scroll = true;
                child.layout(available);
                self.slide.borrow_mut().applying_scroll = false;
            }
            viewport.painted = self.offset.get();
            self.slide.borrow_mut().viewport = viewport;
        }
        child.set_bounds(Rect::new(0., 0., size.width, size.height));
        size
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

// Store the visible left edge and width as fractions of the row so a
// resize during a jump cannot send the selection outside the tab strip.
#[derive(Default)]
pub(super) struct TabSlide {
    // Layout can measure tabs before or after building the live plot.
    // Each takes the original click time independently.
    plot_input: Option<web_time::Instant>,
    input: Option<web_time::Instant>,
    goal: Option<usize>,
    origin: [f64; 2],
    current: [f64; 2],
    animation: Option<Transition>,
}

impl TabSlide {
    pub(super) fn changed(&mut self) {
        self.input = Some(agg_gui::clock::now());
        self.plot_input = self.input;
    }
    pub(super) fn plot_start(&mut self) -> Option<web_time::Instant> {
        self.plot_input.take()
    }
    fn track(&mut self, goal: usize, mode: Motion, row_width: f64, tab: Rect) -> [f64; 2] {
        if row_width <= 0. {
            return [0.; 2];
        }
        let input = self.input.take();
        if mode == Motion::Off || self.goal.is_none() {
            self.animation = None;
        } else if self.goal != Some(goal) {
            self.origin = self.current;
            self.animation = Some(Transition::share_reveal(
                input.unwrap_or_else(agg_gui::clock::now),
                mode,
            ));
        }
        self.goal = Some(goal);
        let progress = self
            .animation
            .as_mut()
            .map_or(1., |a| a.tick_with_motion(mode));
        if progress >= 1. {
            self.animation = None;
        }
        // Interpolate directly between endpoints. Stepping through tab
        // indices makes the highlight swell and shrink over long labels.
        let target = [tab.x / row_width, tab.width / row_width];
        self.current =
            std::array::from_fn(|i| self.origin[i] + (target[i] - self.origin[i]) * progress);
        self.current.map(|v| v * row_width)
    }
}

/// A single sliding selection behind unequal-width ghost buttons. The row
/// keeps ownership of pointer and keyboard input throughout the transition.
pub(super) fn tabs(
    row: FlexRow,
    active: usize,
    slide: Rc<RefCell<TabSlide>>,
    mode: Motion,
    id: &str,
) -> View {
    live_tabs(row, move || (active, mode), slide, id)
}

/// Inventory filters stay mounted across selection changes so keyboard
/// focus survives while the marker, text and results update together.
pub(super) fn live_tabs(
    row: FlexRow,
    selection: impl Fn() -> (usize, Motion) + 'static,
    slide: Rc<RefCell<TabSlide>>,
    id: &str,
) -> View {
    let marker = Container::new()
        .with_background(current_visuals().accent)
        .with_corner_radius(1.)
        .with_name(id);
    Box::new(Tabs {
        children: vec![Box::new(row.with_fit_width(true)), Box::new(marker)],
        selection: Box::new(selection),
        slide,
        bounds: Rect::default(),
    })
}

struct Tabs {
    children: Vec<View>,
    selection: Box<dyn Fn() -> (usize, Motion)>,
    slide: Rc<RefCell<TabSlide>>,
    bounds: Rect,
}
impl Widget for Tabs {
    fn type_name(&self) -> &'static str {
        "NavigationTabs"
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
        HAnchor::FIT
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::CENTER
    }
    fn layout(&mut self, available: Size) -> Size {
        let [row, marker] = self.children.as_mut_slice() else {
            return Size::default();
        };
        let size = row.layout(available);
        row.set_bounds(Rect::new(0., 4., size.width, size.height));
        let (active, mode) = (self.selection)();
        if let Some(button) = row.children().get(active) {
            let [x, width] =
                self.slide
                    .borrow_mut()
                    .track(active, mode, size.width, button.bounds());
            let w = (width - 10.).max(0.);
            marker.layout(Size::new(w, 2.));
            marker.set_bounds(Rect::new(x + 5., 0., w, 2.));
        }
        Size::new(size.width, size.height + 4.)
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let [row, marker] = self.children.as_slice() else {
            return;
        };
        let line = marker.bounds();
        if line.width <= 0. {
            return;
        }
        // Match the Settings section navigator. Derive the tint from the
        // laid-out underline so a reversal cannot put them on different tabs.
        let accent = ctx.visuals().accent;
        let track = row.bounds();
        ctx.begin_path();
        ctx.rounded_rect(line.x - 5., track.y, line.width + 10., track.height, 6.);
        ctx.set_fill_color(accent.with_alpha(0.16));
        ctx.fill();
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(
            self.slide
                .borrow()
                .animation
                .as_ref()
                .and_then(Transition::deadline),
            &self.children,
        )
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
