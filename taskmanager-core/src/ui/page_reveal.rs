//! Ease in the incoming page without retaining two live widget trees.
//! A single translucent fill avoids an offscreen surface and leaves input,
//! layout, text rendering and the persistent window chrome untouched.
use super::instruments::transition::{earliest_frame, Transition};
use crate::{settings::Motion, AppState, Page};
use agg_gui::{DrawCtx, Event, EventResult, HAnchor, Rect, Size, Widget};

pub(super) fn wrap(state: &AppState, content: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(Reveal {
        state: state.clone(),
        shown: None,
        bounds: Rect::default(),
        children: vec![content],
        fade: None,
    })
}

struct Reveal {
    state: AppState,
    shown: Option<Page>,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    fade: Option<Transition>,
}

impl Widget for Reveal {
    fn type_name(&self) -> &'static str {
        "PageReveal"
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
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn layout(&mut self, available: Size) -> Size {
        let size = self.children[0].layout(available);
        self.children[0].set_bounds(Rect::new(0., 0., size.width, size.height));
        size
    }
    fn needs_draw(&self) -> bool {
        self.fade
            .as_ref()
            .and_then(Transition::deadline)
            .is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children[0].needs_draw()
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        earliest_frame(
            self.fade.as_ref().and_then(Transition::deadline),
            &self.children,
        )
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        let page = self.state.page();
        let changed = self.shown.replace(page).is_some_and(|prior| prior != page);
        let mode = self.state.settings().motion;
        // Repeated navigation shares the current reveal so rapid clicks
        // never pulse the brightness or delay the final frame.
        if mode == Motion::Off {
            self.fade = None;
        } else if changed && self.fade.is_none() {
            self.fade = Some(Transition::page_reveal(mode, self.state.page_changed_at()));
        }
        let Some(fade) = &mut self.fade else { return };
        let alpha = fade.tick_with_motion(mode);
        if !fade.is_animating() {
            self.fade = None;
            return;
        }
        ctx.set_fill_color(ctx.visuals().bg_color.with_alpha(alpha as f32));
        ctx.begin_path();
        ctx.rect(0., 0., self.bounds.width, self.bounds.height);
        ctx.fill();
    }
    fn preview_event(&mut self, event: &Event) -> EventResult {
        // Once the user acts inside the page, give its controls and any
        // selection feedback full contrast immediately. Let the event through.
        if matches!(
            event,
            Event::MouseDown { .. } | Event::MouseWheel { .. } | Event::KeyDown { .. }
        ) && self.fade.take().is_some()
        {
            agg_gui::animation::request_draw();
        }
        EventResult::Ignored
    }
    fn on_unconsumed_key(&mut self, key: &agg_gui::Key, mods: agg_gui::Modifiers) -> EventResult {
        super::shortcuts::handle(&self.state, self.children[0].as_mut(), key, mods)
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
