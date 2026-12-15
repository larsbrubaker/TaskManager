//! Publish the next visible inventory frame to retained page hosts. Table
//! painters may visit only a few of thousands of entries. Collect their
//! deadlines as they draw, so offscreen rows can't keep the page awake.
use super::*;
use crate::ui::instruments::transition::{earliest_frame, Transition};
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size};
use web_time::Instant;

#[derive(Default)]
pub(super) struct Schedule {
    pub layout: Frame,
    pub paint: Frame,
}

#[derive(Default)]
pub(super) struct Frame {
    next: Cell<Option<Instant>>,
    disabled: Cell<bool>,
}

impl Frame {
    pub fn tick(&self, slide: &mut Transition) -> f64 {
        if self.disabled.get() {
            return slide.finish();
        }
        let value = slide.tick();
        if let Some(next) = slide.deadline() {
            self.next
                .set(Some(self.next.get().map_or(next, |old| old.min(next))));
        }
        value
    }
}

pub(super) fn wrap(browser: Rc<Browser>, body: View) -> View {
    Box::new(Panel {
        browser,
        bounds: Rect::default(),
        children: vec![body],
    })
}

struct Panel {
    browser: Rc<Browser>,
    bounds: Rect,
    children: Vec<View>,
}

impl Panel {
    fn deadline(&self) -> Option<Instant> {
        let timing = &self.browser.schedule;
        timing
            .layout
            .next
            .get()
            .into_iter()
            .chain(timing.paint.next.get())
            .min()
    }
}

impl Widget for Panel {
    fn type_name(&self) -> &'static str {
        "InventoryPanel"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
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
    fn layout(&mut self, size: Size) -> Size {
        let timing = &self.browser.schedule;
        let off = self.browser.state.settings().motion == crate::settings::Motion::Off;
        timing.layout.disabled.set(off);
        timing.paint.disabled.set(off);
        timing.layout.next.set(None);
        let size = self.children[0].layout(size);
        self.children[0].set_bounds(Rect::new(0., 0., size.width, size.height));
        size
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {
        // A paint-only pass must not drop a pending drawer layout.
        self.browser.schedule.paint.next.set(None);
    }
    fn needs_draw(&self) -> bool {
        self.deadline()
            .is_some_and(|next| next <= agg_gui::clock::now())
            || self.children[0].needs_draw()
    }
    fn next_draw_deadline(&self) -> Option<Instant> {
        earliest_frame(self.deadline(), &self.children)
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
