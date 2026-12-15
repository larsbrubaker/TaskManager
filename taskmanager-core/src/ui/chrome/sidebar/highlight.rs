//! Paint a single moving background behind the live navigation rows.
//! The rows themselves never move, so hit targets and keyboard focus stay put.
use super::*;
use crate::{settings::Motion, ui::instruments::transition::Transition};
use agg_gui::{
    widget::find_widget_screen_rect, DrawCtx, Event, EventResult, Rect, Size, WidgetBase,
};

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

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

    fn advance(&mut self, selected: bool, motion: Motion, start: Option<web_time::Instant>) -> f64 {
        let to = if selected { 1. } else { 0. };
        if motion == Motion::Off {
            self.fade = None;
        } else if self.selected != selected {
            self.fade = Some(Transition::drawer_at(
                self.opacity,
                to,
                motion,
                start.unwrap_or_else(agg_gui::clock::now),
            ));
        }
        self.selected = selected;
        self.opacity = self
            .fade
            .as_mut()
            .map_or(to, |fade| fade.tick_for_widget(motion));
        if self.fade.as_ref().is_some_and(|fade| !fade.is_animating()) {
            self.fade = None;
        }
        self.opacity
    }
}

// Row pitch changes as the window shrinks, but the MORE divider stays
// fixed. Interpolate both contributions on one clock so a resize or
// reversal keeps the painted position without restarting the slide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Position {
    row: f64,
    divider: f64,
}

impl Position {
    fn for_page(page: Page) -> Option<Self> {
        let row = Page::SIDEBAR.iter().position(|&p| p == page)?;
        Some(Self {
            row: row as f64,
            divider: if page.group() == PageGroup::More {
                DIVIDER_HEIGHT
            } else {
                0.
            },
        })
    }

    fn towards(self, end: Self, t: f64) -> Self {
        Self {
            row: self.row + (end.row - self.row) * t,
            divider: self.divider + (end.divider - self.divider) * t,
        }
    }

    fn offset(self, height: f64) -> f64 {
        self.row * (height + ROW_GAP) + self.divider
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
    selection: Rc<RefCell<Selection>>,
}

impl Rows {
    pub(super) fn new(state: &AppState, fonts: &Fonts, selection: Rc<RefCell<Selection>>) -> Self {
        let layout = RowLayout::fit(f64::INFINITY);
        Self {
            selection,
            layout,
            base: WidgetBase::new().with_h_anchor(HAnchor::STRETCH),
            bounds: Rect::default(),
            state: state.clone(),
            fonts: fonts.clone(),
            version: state.page_version(),
            children: vec![nav_rows(state, fonts, layout)],
        }
    }

    fn deadline(&self) -> Option<web_time::Instant> {
        self.selection.borrow().deadline()
    }
}

// Keep only motion state alive when an appearance change rebuilds the tree.
pub(super) struct Selection {
    target: Option<Position>,
    origin: Position,
    position: Position,
    slide: Option<Transition>,
    last_page: Page,
    row: Highlight,
    footer: Highlight,
    pub(super) footer_opacity: Rc<Cell<f64>>,
}
impl Selection {
    pub(super) fn new(state: &AppState) -> Self {
        let inline = state.page() == Page::Settings;
        let footer = Highlight::new(inline || state.settings_window().get());
        Self {
            last_page: state.page(),
            row: Highlight::new(!inline),
            footer_opacity: Rc::new(Cell::new(footer.opacity)),
            footer,
            target: None,
            origin: Position::default(),
            position: Position::default(),
            slide: None,
        }
    }
    fn deadline(&self) -> Option<web_time::Instant> {
        [&self.slide, &self.row.fade, &self.footer.fade]
            .into_iter()
            .filter_map(|slot| slot.as_ref()?.deadline())
            .min()
    }
    fn move_to(&mut self, target: Position, mode: Motion, start: web_time::Instant) {
        if self.target.is_none() || mode == Motion::Off {
            self.slide = None;
            self.position = target;
        } else if self.target != Some(target) {
            self.origin = self.position;
            self.slide = Some(Transition::share_reveal(start, mode));
        }
        self.target = Some(target);
        if let Some(slide) = self.slide.as_mut() {
            self.position = self.origin.towards(target, slide.tick_for_widget(mode));
            if !slide.is_animating() {
                self.position = target;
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
        let mut selection = self.selection.borrow_mut();
        let start = self.state.page_changed_at();
        // A floating Settings window can open or close without changing pages.
        let row_selected = !inline;
        let footer_start = if selection.row.selected != row_selected {
            Some(start)
        } else {
            self.state.settings_window_changed_at()
        };
        let footer = selection.footer.advance(active, mode, footer_start);
        selection.footer_opacity.set(footer);
        let opacity = selection.row.advance(row_selected, mode, Some(start));
        if opacity == 0. {
            selection.target = None;
            selection.slide = None;
            return;
        }
        if !inline {
            selection.last_page = page;
        }
        let id = nav_row_id(selection.last_page.id());
        let Some(r) = find_widget_screen_rect(self.children[0].as_ref(), &id) else {
            return;
        };
        let Some(target) = Position::for_page(selection.last_page) else {
            return;
        };
        selection.move_to(target, mode, start);
        let y = r.y + (target.offset(r.height) - selection.position.offset(r.height));
        let fill = selection_fill(&ctx.visuals());
        ctx.set_fill_color(fill.with_alpha(fill.a * opacity as f32));
        ctx.begin_path();
        ctx.rounded_rect(r.x, y, r.width, r.height, PILL_RADIUS);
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
        let mut rows = Selection::new(&state);
        let pos = |page| Position::for_page(page).expect("sidebar row");
        let move_to = |rows: &mut Selection, page| {
            rows.move_to(pos(page), state.settings().motion, clock::now());
        };
        move_to(&mut rows, Page::Benchmarks);
        assert!(rows.deadline().is_none());
        move_to(&mut rows, Page::Summary);
        clock::advance(Duration::from_millis(80));
        move_to(&mut rows, Page::Summary);
        let mid = rows.position;
        assert!(mid.row > 0. && mid.row < pos(Page::Benchmarks).row);
        assert!(mid.divider > 0. && mid.divider < DIVIDER_HEIGHT);
        move_to(&mut rows, Page::Connections);
        assert_eq!(rows.position, mid);
        clock::advance(Duration::from_millis(220));
        move_to(&mut rows, Page::Connections);
        assert_eq!(rows.position, pos(Page::Connections));
        assert!(rows.deadline().is_none());
        move_to(&mut rows, Page::Performance);
        state.edit_settings(|p| p.motion = Motion::Off);
        move_to(&mut rows, Page::Performance);
        assert_eq!(rows.position, pos(Page::Performance));
        assert!(rows.deadline().is_none());
    }
}
