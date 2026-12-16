//! Reversible fade for rankings. Swap the displayed metric only at zero opacity.
use super::{VAnchor, View, Widget};
use crate::settings::Motion;
use crate::ui::instruments::transition::Transition;
use agg_gui::{DrawCtx, EventResult, HAnchor, Rect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Switch {
    alternate: Rc<Cell<bool>>,
    pub(super) shown: Cell<bool>,
    fade: RefCell<Option<Transition>>,
}

impl Switch {
    pub(super) fn new(alternate: Rc<Cell<bool>>) -> Self {
        Self {
            shown: Cell::new(alternate.get()),
            alternate,
            fade: RefCell::default(),
        }
    }

    pub(super) fn deadline(&self) -> Option<web_time::Instant> {
        self.fade.borrow().as_ref().and_then(Transition::deadline)
    }

    pub(super) fn level(&self) -> f64 {
        self.level_with(Transition::tick)
    }

    fn level_with(&self, tick: impl FnOnce(&mut Transition) -> f64) -> f64 {
        let sign = if self.alternate.get() { 1. } else { -1. };
        sign * self.fade.borrow_mut().as_mut().map_or(1., tick)
    }

    pub(super) fn toggle(&self, mode: Motion) {
        let target = !self.alternate.get();
        let from = self.level_with(|fade| fade.last_value());
        self.alternate.set(target);
        // Express the signed phase relative to the new destination. A
        // reversal then takes exactly as long as the distance already faded.
        self.fade.replace(Some(Transition::fade_phase(
            if target { from } else { -from },
            mode,
        )));
    }

    pub(super) fn advance(&self, mode: Motion) -> bool {
        if mode == Motion::Off {
            self.fade.replace(None);
            self.shown.set(self.alternate.get());
        } else {
            self.shown
                .set(self.level_with(|fade| fade.tick_with_motion(mode)) >= 0.);
        }
        self.shown.get()
    }
}

pub(super) fn event_rate(n: f64) -> String {
    if n > 0. && n < 0.05 {
        "<0.1".into()
    } else {
        format!("{n:.1}")
    }
}

/// Measure localized captions against the actual space beside controls.
/// Keep the alternate label mounted off-tree so resizing allocates nothing.
pub(super) fn caption(full: View, short: View) -> View {
    caption_with_reserve(full, short, 0.)
}

/// Reserve room for fluctuating values so the prefix stays stable between samples.
pub(super) fn caption_with_reserve(full: View, short: View, reserve: f64) -> View {
    Box::new(Caption {
        reserve,
        bounds: Rect::default(),
        active: vec![full],
        spare: short,
        compact: false,
    })
}
struct Caption {
    reserve: f64,
    bounds: Rect,
    active: Vec<View>,
    spare: View,
    compact: bool,
}
impl Widget for Caption {
    fn type_name(&self) -> &'static str {
        "RankingCaption"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn children(&self) -> &[View] {
        &self.active
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.active
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::CENTER
    }
    fn layout(&mut self, size: agg_gui::Size) -> agg_gui::Size {
        let full = if self.compact {
            &mut self.spare
        } else {
            &mut self.active[0]
        };
        let natural = full.layout(agg_gui::Size::new(f64::MAX, size.height));
        // A fitted column measured without a width still needs its final
        // allocation so both readouts can use the entire cell.
        let stretch = self.reserve > 0.;
        let compact = natural.width.max(self.reserve) + f64::from(stretch) > size.width;
        if compact != self.compact {
            std::mem::swap(&mut self.active[0], &mut self.spare);
            self.compact = compact;
        }
        let shown = if compact || stretch {
            self.active[0].layout(size)
        } else {
            natural
        };
        self.active[0].set_bounds(Rect::new(
            0.,
            0.,
            if stretch { size.width } else { shown.width },
            shown.height,
        ));
        agg_gui::Size::new(size.width, shown.height)
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &agg_gui::Event) -> EventResult {
        EventResult::Ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::clock;
    use std::time::Duration;

    #[test]
    fn paired_counters_follow_a_live_rate_change_without_restarting() {
        let _time = clock::scoped_virtual(None);
        let switch = Switch::default();
        let start = clock::now();
        switch.toggle(Motion::Fps120);
        clock::advance(Duration::from_millis(50));
        assert!(!switch.advance(Motion::Fps120));
        let before = switch.level();
        assert!(!switch.advance(Motion::Fps30));
        assert_eq!(switch.level(), before);
        assert_eq!(
            switch.deadline(),
            Some(clock::now() + Duration::from_secs_f64(1. / 30.))
        );
        clock::advance(start + Duration::from_millis(210) - clock::now());
        assert!(switch.advance(Motion::Fps30));
        assert_eq!(switch.deadline(), None);
    }

    #[test]
    fn rankings_fade_evenly_in_both_directions_and_reverse_in_place() {
        let _time = clock::scoped_virtual(None);
        let switch = Switch::default();
        let mode = Motion::Fps60;
        for initial in [false, true] {
            switch.toggle(mode);
            clock::advance(Duration::from_millis(50));
            assert_eq!(switch.advance(mode), initial);
            let level = switch.level();
            assert!((0.4..0.6).contains(&level.abs()));
            clock::advance(Duration::from_millis(45));
            switch.toggle(mode);
            assert_eq!(switch.level(), level);
            clock::advance(Duration::from_millis(55));
            assert_eq!(switch.level().abs(), 1.);
            switch.toggle(mode);
            clock::advance(Duration::from_millis(210));
            assert_eq!(switch.advance(mode), !initial);
            assert_eq!(switch.level().abs(), 1.);
        }
        switch.toggle(Motion::Off);
        assert!(switch.advance(Motion::Off));
        assert_eq!(switch.level(), 1.);
    }
}
