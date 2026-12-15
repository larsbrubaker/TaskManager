//! Paint a single moving background behind the live navigation rows.
//! The rows themselves never move, so hit targets and keyboard focus stay put.
use super::*;
use crate::{settings::Motion, ui::instruments::transition::Transition};
use agg_gui::{
    widget::find_widget_screen_rect, DrawCtx, Event, EventResult, Rect, Size, WidgetBase,
};

use std::{cell::Cell, rc::Rc};

/// The footer is separated from the rows by a variable gap and sometimes
/// a logo. Crossfade in place instead of sliding through that space.
struct Highlight {
    selected: bool,
    opacity: f64,
    fade: Option<Transition>,
}

impl Highlight {
    fn new(selected: bool) -> Self {
        Self {
            selected,
            opacity: if selected { 1. } else { 0. },
            fade: None,
        }
    }

    fn advance(&mut self, selected: bool, motion: Motion) -> f64 {
        let to = if selected { 1. } else { 0. };
        if motion == Motion::Off {
            self.fade = None;
        } else if self.selected != selected {
            self.fade = Some(Transition::drawer(self.opacity, to, motion));
        }
        self.selected = selected;
        self.opacity = self
            .fade
            .as_mut()
            .map_or(to, |fade| fade.tick_with_motion(motion));
        if self.fade.as_ref().is_some_and(|fade| !fade.is_animating()) {
            self.fade = None;
        }
        self.opacity
    }
}

pub(super) struct Rows {
    base: WidgetBase,
    bounds: Rect,
    state: AppState,
    fonts: Fonts,
    version: u64,
    layout: RowLayout,
    children: Vec<Box<dyn Widget>>,
    target: Option<f64>,
    position: f64,
    slide: Option<Transition>,
    last_page: Page,
    row: Highlight,
    footer: Highlight,
    pub(super) footer_opacity: Rc<Cell<f64>>,
}
impl Rows {
    pub(super) fn new(state: &AppState, fonts: &Fonts) -> Self {
        let layout = RowLayout::fit(f64::INFINITY);
        let inline = state.page() == Page::Settings;
        let footer = Highlight::new(inline || state.settings_window().get());
        Self {
            last_page: state.page(),
            row: Highlight::new(!inline),
            footer_opacity: Rc::new(Cell::new(footer.opacity)),
            footer,
            layout,
            base: WidgetBase::new().with_h_anchor(HAnchor::STRETCH),
            bounds: Rect::default(),
            state: state.clone(),
            fonts: fonts.clone(),
            version: state.page_version(),
            children: vec![nav_rows(state, fonts, layout)],
            target: None,
            position: 0.,
            slide: None,
        }
    }
    fn deadline(&self) -> Option<web_time::Instant> {
        [&self.slide, &self.row.fade, &self.footer.fade]
            .into_iter()
            .filter_map(|slot| slot.as_ref()?.deadline())
            .min()
    }
    fn move_to(&mut self, y: f64) {
        let mode = self.state.settings().motion;
        if self.target.is_none() || mode == Motion::Off {
            self.slide = None;
            self.position = y;
        } else if self.target != Some(y) {
            self.slide = Some(Transition::navigation(self.position, y, mode));
        }
        self.target = Some(y);
        if let Some(slide) = self.slide.as_mut() {
            self.position = slide.tick_with_motion(mode);
            if !slide.is_animating() {
                self.slide = None;
            }
        }
    }
}

impl Widget for Rows {
    fn type_name(&self) -> &'static str {
        "NavigationRows"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }
    fn layout(&mut self, available: Size) -> Size {
        let layout = RowLayout::fit(available.height);
        // Y-up row coordinates change with the viewport. Only animate navigation.
        if self.bounds.height != available.height {
            self.target = None;
            self.slide = None;
        }
        if self.state.page_version() != self.version || self.layout != layout {
            self.layout = layout;
            self.version = self.state.page_version();
            self.children[0] = nav_rows(&self.state, &self.fonts, layout);
        }
        let size = self.children[0].layout(available);
        self.bounds = Rect::new(0., 0., size.width, size.height);
        self.children[0].set_bounds(self.bounds);
        size
    }
    fn needs_draw(&self) -> bool {
        self.deadline().is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children.iter().any(|child| child.needs_draw())
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let page = self.state.page();
        let inline = page == Page::Settings;
        let mode = self.state.settings().motion;
        let active = inline || self.state.settings_window().get();
        self.footer_opacity.set(self.footer.advance(active, mode));
        let opacity = self.row.advance(!inline, mode);
        if opacity == 0. {
            self.target = None;
            self.slide = None;
            return;
        }
        if !inline {
            self.last_page = page;
        }
        let id = nav_row_id(self.last_page.id());
        let Some(r) = find_widget_screen_rect(self.children[0].as_ref(), &id) else {
            return;
        };
        self.move_to(r.y);
        let fill = selection_fill(&ctx.visuals());
        ctx.set_fill_color(fill.with_alpha(fill.a * opacity as f32));
        ctx.begin_path();
        ctx.rounded_rect(r.x, self.position, r.width, r.height, PILL_RADIUS);
        ctx.fill();
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(self.deadline(), &self.children)
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agg_gui::{clock, ui_thread};
    use std::time::Duration;
    #[test]
    fn retargets_from_painted_position_and_respects_reduced_motion() {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let _time = clock::scoped_virtual(None);
        let state = AppState::new();
        let fonts = crate::install_theme_and_fonts(1.).expect("fonts");
        let mut rows = Rows::new(&state, &fonts);
        rows.move_to(400.);
        assert!(!rows.needs_draw());
        rows.move_to(100.);
        clock::advance(Duration::from_millis(80));
        rows.move_to(100.);
        let mid = rows.position;
        assert!(mid > 100. && mid < 400.);
        rows.move_to(300.);
        assert_eq!(rows.position, mid);
        clock::advance(Duration::from_millis(220));
        rows.move_to(300.);
        assert_eq!(rows.position, 300.);
        assert!(!rows.needs_draw());
        rows.move_to(40.);
        state.edit_settings(|p| p.motion = Motion::Off);
        rows.move_to(40.);
        assert_eq!(rows.position, 40.);
        assert!(!rows.needs_draw());
    }
}
