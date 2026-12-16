//! Keep the open Settings panel usable as the host shrinks. Window normally
//! fits on open only, preserving saved desktop positions during OS resizes.
//! This panel has no persisted geometry. Restore its preferred rectangle when
//! room returns, unless the user has moved or resized it in the meantime.
use super::View;
use agg_gui::{DrawCtx, Event, EventResult, Point, Rect, Size, Stack, Widget, Window};
use std::{cell::Cell, rc::Rc};

pub(super) fn constrain(window: Window) -> View {
    let reset = Rc::new(Cell::new(None));
    let maximized = Rc::new(Cell::new(false));
    let window = window
        .with_reset_cell(reset.clone())
        .with_maximized_cell(maximized.clone());
    Box::new(Floating {
        layer: Stack::new()
            .with_hit_children_only(true)
            .add(Box::new(window)),
        reset,
        maximized,
        viewport: None,
        adjusted: None,
    })
}

struct Floating {
    layer: Stack,
    reset: Rc<Cell<Option<Rect>>>,
    maximized: Rc<Cell<bool>>,
    viewport: Option<Size>,
    adjusted: Option<(Rect, Rect)>,
}

impl Floating {
    fn fit(&mut self, size: Size) {
        if self.maximized.get() || !self.layer.children()[0].is_visible() {
            self.viewport = None;
            return;
        }
        if size.width < 1. || size.height < 1. || self.viewport.replace(size) == Some(size) {
            return;
        }
        let Some(window) = self.layer.children_mut()[0]
            .as_any_mut()
            .and_then(|w| w.downcast_mut::<Window>())
        else {
            return;
        };
        // A reset takes the expanded height. Restore the folded state before
        // layout so the panel never flashes open or forgets its full height.
        let folded = window.is_collapsed();
        if folded {
            window.set_collapsed(false);
        }
        let actual = window.bounds();
        let preferred = self
            .adjusted
            .take()
            .filter(|(last, _)| *last == actual)
            .map_or(actual, |(_, original)| original);
        let width = preferred.width.min(size.width);
        let height = preferred.height.min(size.height);
        let target = Rect::new(
            preferred.x.clamp(0., size.width - width),
            preferred.y.clamp(0., size.height - height),
            width,
            height,
        );
        if target != actual {
            self.reset.set(Some(target));
            window.set_bounds(target);
        }
        if target != preferred {
            self.adjusted = Some((target, preferred));
        }
        if folded {
            window.set_collapsed(true);
        }
    }
}

impl Widget for Floating {
    fn type_name(&self) -> &'static str {
        "SettingsLayer"
    }
    fn bounds(&self) -> Rect {
        self.layer.bounds()
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.layer.set_bounds(bounds);
    }
    fn children(&self) -> &[View] {
        self.layer.children()
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        self.layer.children_mut()
    }
    fn hit_test(&self, point: Point) -> bool {
        self.layer.hit_test(point)
    }
    fn layout(&mut self, size: Size) -> Size {
        self.fit(size);
        self.layer.layout(size)
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
