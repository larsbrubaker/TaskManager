//! The largest-files table slides up from the bottom. Keep the same map
//! and table mounted through reversals, selection changes and scan updates.
use super::*;
use crate::ui::instruments::transition::Transition;
use agg_gui::{DrawCtx, Event, Rect, Size};

pub(super) struct Drawer {
    bounds: Rect,
    disk: Rc<Disk>,
    fonts: Fonts,
    children: Vec<View>,
}
#[derive(Default)]
pub(super) struct Motion {
    slide: Option<Transition>,
    expanded: Option<bool>,
    openness: f64,
}
impl Drawer {
    pub(super) fn new(disk: Rc<Disk>, fonts: &Fonts) -> Self {
        let (key, d, f) = (disk.clone(), disk.clone(), fonts.clone());
        let map = Rebuilder::new(
            move || key.version().wrapping_add(key.state().settings_version()),
            move || panel(&d, &f),
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
        Self {
            bounds: Rect::default(),
            disk,
            fonts: fonts.clone(),
            children: vec![Box::new(map)],
        }
    }
}
impl Widget for Drawer {
    fn type_name(&self) -> &'static str {
        "DiskDrawer"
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
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn needs_draw(&self) -> bool {
        self.disk
            .drawer
            .borrow()
            .slide
            .as_ref()
            .and_then(Transition::deadline)
            .is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children.iter().any(|c| c.needs_draw())
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(
            self.disk
                .drawer
                .borrow()
                .slide
                .as_ref()
                .and_then(Transition::deadline),
            &self.children,
        )
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn layout(&mut self, size: Size) -> Size {
        let mode = self.disk.state().settings().motion;
        let expanded = self.disk.expanded.get();
        let target = f64::from(expanded);
        // Animate a fraction of the available space so a window resize never
        // starts a second slide or leaves the map smaller than its minimum.
        let travel = (size.height - 160.).clamp(0., 188.);
        let mut motion = self.disk.drawer.borrow_mut();
        let previous = motion.expanded.replace(expanded);
        if previous.is_none() || mode == crate::settings::Motion::Off || travel == 0. {
            motion.openness = target;
            motion.slide = None;
        } else if previous != Some(expanded) {
            motion.slide = Some(Transition::drawer_fraction(motion.openness, target, mode));
        }
        if let Some(slide) = motion.slide.as_mut() {
            let position = slide.tick_with_motion(mode);
            if !slide.is_animating() {
                motion.slide = None;
            }
            motion.openness = position;
        }
        let goal = travel * target;
        let h = (travel * motion.openness).round().min(travel);
        drop(motion);
        self.disk.geometry.set_remaining_height(h - goal);
        let map = Size::new(size.width, size.height - h);
        self.children[0].layout(map);
        // Only a history click requests re-anchoring. Measure the new
        // breakdown before applying the offset, without a frame at the old one.
        if let Some(bottom) = self.disk.history_anchor.take() {
            let offset = &self.disk.files.view.disk_sidebar;
            let target = (self.disk.sidebar_max.get() - bottom).max(0.);
            if (target - offset.get()).abs() > 0.5 {
                offset.set(target);
                self.children[0].layout(map);
            }
        }
        self.children[0].set_bounds(Rect::new(0., h, map.width, map.height));
        if h > 10. {
            if self.children.len() == 1 {
                self.children
                    .push(table(self.disk.files.clone(), &self.fonts));
            }
            let list = Size::new(size.width, h - 10.);
            self.children[1].layout(list);
            self.children[1].set_bounds(Rect::new(0., 0., list.width, list.height));
        } else {
            self.children.truncate(1);
        }
        size
    }
}
