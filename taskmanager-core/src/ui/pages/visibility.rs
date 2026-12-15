//! Skip the paint traversal for fully clipped static content.
use super::*;
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size};

/// Only wrap content with no paint-driven state. Layout, live bindings and
/// hit testing still run offscreen. Keep graphs and meters outside this
/// gate so they advance their animation clocks even when scrolled away.
pub(super) fn when_visible(child: View) -> View {
    Box::new(StaticContent {
        bounds: Rect::default(),
        children: vec![child],
    })
}

struct StaticContent {
    bounds: Rect,
    children: Vec<View>,
}

impl Widget for StaticContent {
    fn type_name(&self) -> &'static str {
        "StaticContent"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn h_anchor(&self) -> HAnchor {
        self.children[0].h_anchor()
    }
    fn v_anchor(&self) -> VAnchor {
        self.children[0].v_anchor()
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn layout(&mut self, size: Size) -> Size {
        let measured = self.children[0].layout(size);
        self.children[0].set_bounds(Rect::new(0., 0., measured.width, measured.height));
        measured
    }
    fn skip_paint_when_clipped_out(&self) -> bool {
        true
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
