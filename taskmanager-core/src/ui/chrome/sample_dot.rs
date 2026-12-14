//! The health dot stays solid. A short ring marks each new live reading,
//! timed from ingestion so a theme rebuild cannot restart the animation.
use super::{status_bar::dot_color, STATUS_DOT_ID};
use crate::{
    state::{AppState, StatusLevel},
    ui::instruments::transition::Transition,
    Fonts,
};
use agg_gui::{
    current_visuals, Color, DrawCtx, Event, EventResult, Rect, Size, VAnchor, Widget, WidgetBase,
};

pub(super) struct SampleDot {
    base: WidgetBase,
    children: Vec<Box<dyn Widget>>,
    bounds: Rect,
    color: Color,
    pulse: Option<Transition>,
}

impl SampleDot {
    pub(super) fn new(state: &AppState, f: &Fonts, level: StatusLevel) -> Self {
        let settings = state.settings();
        let sampled = state.telemetry().and_then(|data| data.sampled_at);
        let mut dot = Self {
            base: WidgetBase::new().with_name(STATUS_DOT_ID),
            children: vec![],
            bounds: Rect::default(),
            color: dot_color(level, &current_visuals()),
            pulse: None,
        };
        if level != StatusLevel::Neutral && !state.replaying() {
            if let Some(at) = sampled {
                dot.pulse = Some(Transition::at(0., 1., settings.motion, at));
                dot = dot.with_tooltip(format!(
                    "{} · {}",
                    f.tr("Sampling interval"),
                    settings.interval.label()
                ));
            }
        }
        dot
    }
}

impl Widget for SampleDot {
    fn type_name(&self) -> &'static str {
        "SampleDot"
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
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::CENTER
    }
    fn layout(&mut self, _: Size) -> Size {
        Size::new(20., 20.)
    }
    fn needs_draw(&self) -> bool {
        self.next_draw_deadline()
            .is_some_and(|t| agg_gui::clock::now() >= t)
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        self.pulse.as_ref().and_then(Transition::deadline)
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let t = self.pulse.as_mut().map_or(1., Transition::tick);
        if t < 1. {
            ctx.set_fill_color(self.color.with_alpha((0.34 * (1. - t)) as f32));
            ctx.begin_path();
            ctx.circle(10., 10., 5. + 5. * t);
            ctx.fill();
        }
        ctx.set_fill_color(self.color);
        ctx.begin_path();
        ctx.circle(10., 10., 4.);
        ctx.fill();
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
