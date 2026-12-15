//! Ease in the incoming page without retaining two live widget trees.
//! A single translucent fill avoids an offscreen surface and leaves input,
//! layout, text rendering and the persistent window chrome untouched.
use super::instruments::transition::{earliest_frame, Transition};
use crate::{settings::Motion, AppState, Page};
use agg_gui::{DrawCtx, Event, EventResult, HAnchor, Rect, Size, Widget};

use std::{cell::RefCell, rc::Rc};

// The appearance rebuilder replaces the widgets, but the incoming page
// should keep its original frame schedule in the new colors and language.
#[derive(Clone, Default)]
pub(super) struct Playback(Rc<RefCell<Progress>>);

#[derive(Default)]
struct Progress {
    shown: Option<Page>,
    fade: Option<Transition>,
}

impl Playback {
    pub(super) fn wrap(&self, state: &AppState, content: Box<dyn Widget>) -> Box<dyn Widget> {
        Box::new(Reveal {
            state: state.clone(),
            playback: self.clone(),
            bounds: Rect::default(),
            children: vec![content],
        })
    }

    fn deadline(&self) -> Option<web_time::Instant> {
        self.0.borrow().fade.as_ref().and_then(Transition::deadline)
    }

    fn opacity(&self, state: &AppState) -> Option<f32> {
        let mut progress = self.0.borrow_mut();
        let page = state.page();
        let changed = progress
            .shown
            .replace(page)
            .is_some_and(|prior| prior != page);
        let mode = state.settings().motion;
        if mode == Motion::Off {
            progress.fade = None;
            return None;
        }
        // Rapid navigation shares the current reveal. A click after its
        // end gets a new one even if the last frame was never painted.
        let start = state.page_changed_at();
        if changed
            && progress
                .fade
                .as_ref()
                .is_none_or(|fade| fade.ended_by(start))
        {
            progress.fade = Some(Transition::page_reveal(mode, start));
        }
        let fade = progress.fade.as_mut()?;
        let alpha = fade.tick_for_widget(mode);
        if !fade.is_animating() {
            progress.fade = None;
            return None;
        }
        Some(alpha as f32)
    }
}

struct Reveal {
    state: AppState,
    playback: Playback,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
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
        self.playback
            .deadline()
            .is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children[0].needs_draw()
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        earliest_frame(self.playback.deadline(), &self.children)
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        let Some(alpha) = self.playback.opacity(&self.state) else {
            return;
        };
        ctx.set_fill_color(ctx.visuals().bg_color.with_alpha(alpha));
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
        ) && self.playback.0.borrow_mut().fade.take().is_some()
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
