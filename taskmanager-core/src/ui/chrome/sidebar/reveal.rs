//! Translate the fixed-width sidebar off the left edge while giving its
//! released space to the page. Keep the slide across appearance rebuilds.
use super::{AppState, Widget, SIDEBAR_WIDTH};
use crate::{
    settings::Motion,
    ui::instruments::transition::{earliest_frame, Transition},
};
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size, VAnchor};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Slide {
    target: Option<bool>,
    width: f64,
    progress: Option<Transition>,
}

impl Slide {
    fn advance(&mut self, state: &AppState) -> f64 {
        let shown = state.sidebar_visible();
        let mode = state.settings().motion;
        let end = if shown { SIDEBAR_WIDTH } else { 0. };
        if mode == Motion::Off || self.target.is_none() {
            self.progress = None;
        } else if self.target != Some(shown) {
            self.progress = Some(Transition::sidebar(
                self.width,
                end,
                mode,
                state.sidebar_changed_at(),
            ));
        }
        self.target = Some(shown);
        self.width = match self.progress.as_mut() {
            Some(slide) => {
                let value = slide.tick_for_widget(mode);
                if !slide.is_animating() {
                    self.progress = None;
                }
                value
            }
            None => end,
        };
        self.width.round()
    }
}

#[derive(Default, Clone)]
pub(in crate::ui) struct Reveal(Rc<RefCell<Slide>>);

impl Reveal {
    pub(in crate::ui) fn wrap(&self, state: &AppState, panel: Box<dyn Widget>) -> Box<dyn Widget> {
        Box::new(Viewport {
            state: state.clone(),
            slide: self.clone(),
            children: vec![panel],
            bounds: Rect::default(),
        })
    }
}

struct Viewport {
    state: AppState,
    slide: Reveal,
    children: Vec<Box<dyn Widget>>,
    bounds: Rect,
}

impl Viewport {
    fn deadline(&self) -> Option<web_time::Instant> {
        self.slide
            .0
            .borrow()
            .progress
            .as_ref()
            .and_then(Transition::deadline)
    }
}

impl Widget for Viewport {
    fn type_name(&self) -> &'static str {
        "SidebarViewport"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        // Hover paths follow pointer events. A stationary pointer can
        // otherwise show a tip for a button that has slid away beneath it.
        if self.bounds.height > 0. && self.bounds.width != bounds.width {
            agg_gui::widgets::tooltip::controller::clear();
        }
        self.bounds = bounds;
        // The row measures before placing. Use its final rounded width so
        // crossing a frame boundary between passes never opens a seam.
        self.children[0].set_bounds(Rect::new(
            bounds.width - SIDEBAR_WIDTH,
            0.,
            SIDEBAR_WIDTH,
            bounds.height,
        ));
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::STRETCH
    }
    fn is_visible(&self) -> bool {
        let slide = self.slide.0.borrow();
        self.state.sidebar_visible() || slide.width > 0. || slide.progress.is_some()
    }
    fn layout(&mut self, available: Size) -> Size {
        let width = self.slide.0.borrow_mut().advance(&self.state);
        if self.is_visible() {
            self.children[0].layout(Size::new(SIDEBAR_WIDTH, available.height));
        }
        Size::new(width, available.height)
    }
    fn needs_draw(&self) -> bool {
        self.is_visible()
            && (self.deadline().is_some_and(|t| agg_gui::clock::now() >= t)
                || self.children[0].needs_draw())
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        if !self.is_visible() {
            return None;
        }
        earliest_frame(self.deadline(), &self.children)
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
