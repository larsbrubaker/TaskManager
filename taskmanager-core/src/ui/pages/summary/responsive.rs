//! The Summary row count depends on the actual space its parent grants it.
//! Keep the same widget tree between samples unless a row boundary is crossed.
use super::*;
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size, WidgetBase};

pub(super) struct Dashboard {
    state: AppState,
    icons: icons::Shared,
    fonts: Fonts,
    base: WidgetBase,
    bounds: Rect,
    key: Option<(u64, usize, u64, bool)>,
    children: Vec<View>,
}
impl Dashboard {
    pub fn new(state: AppState, fonts: Fonts) -> Self {
        Self {
            icons: icons::shared(&state),
            state,
            fonts,
            base: WidgetBase::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH),
            bounds: Rect::default(),
            key: None,
            children: vec![],
        }
    }
}
impl Widget for Dashboard {
    fn type_name(&self) -> &'static str {
        "Dashboard"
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
    fn layout(&mut self, size: Size) -> Size {
        // The top cards take 1.92 of 2.92 flex units. Reserve room for
        // padding, fixed tiles and headings. Compact rows use two lines.
        let compact = size.width < 830.;
        let (header, pitch) = if compact { (54., 38.) } else { (76., 26.) };
        let limit = (((size.height - 130.) * 1.92 / 2.92 - header) / pitch)
            .floor()
            .clamp(1., 100.) as usize;
        self.icons.borrow_mut().poll(self.state.settings().motion);
        let data = self.state.telemetry();
        let key = (
            data.as_ref().map_or(0, |d| d.generation()),
            limit,
            self.state.settings_version(),
            compact,
        );
        if self.key != Some(key) {
            self.key = Some(key);
            self.children.clear();
            self.children.push(match data {
                Some(data) => dashboard(
                    &self.state,
                    &data,
                    &self.fonts,
                    limit,
                    compact,
                    agg_gui::widget::WidgetId::of(self),
                    &self.icons,
                ),
                None => Box::new(
                    label(
                        &self.fonts,
                        self.fonts.tr("Waiting for the first sample…"),
                        15.,
                    )
                    .with_h_anchor(HAnchor::CENTER),
                ),
            });
        }
        let child = &mut self.children[0];
        let measured = child.layout(size);
        self.bounds = Rect::new(0., 0., measured.width, measured.height);
        child.set_bounds(self.bounds);
        measured
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

// Narrow cards pair the name with CPU and the PID with resident memory.
// Keep the numeric fields at their intrinsic widths before clipping a name.
pub(super) fn compact_process(
    state: &AppState,
    fonts: &Fonts,
    s: &std::sync::Arc<Snapshot>,
    icons: &icons::Shared,
    key: crate::ProcessKey,
    [pid, name, util, bytes]: [String; 4],
    index: usize,
) -> View {
    let v = current_visuals();
    let muted = v.text_dim.lerp(v.text_color, 0.42);
    let first = row()
        .with_gap(3.)
        .add_flex(
            Box::new(
                label(fonts, &name, 11.5)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(name),
            ),
            1.,
        )
        .add(Box::new(
            label(fonts, util, 11.5).with_color(ink(Channel::Cpu)),
        ));
    let second = row()
        .with_gap(3.)
        .add_flex(
            Box::new(
                label(fonts, format!("PID {pid}"), 10.5)
                    .with_color(muted)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_name(format!("compact-pid-{index}")),
            ),
            1.,
        )
        .add(Box::new(
            label(fonts, bytes, 10.5)
                .with_color(muted)
                .with_name(format!("compact-memory-{index}")),
        ));
    let text = column()
        .with_gap(0.)
        .with_v_anchor(VAnchor::CENTER)
        .add(Box::new(first))
        .add(Box::new(second));
    let mut line = row()
        .with_gap(5.)
        .with_padding(2.)
        .add(icons::view(icons, state, fonts, Some(s), key, 18.))
        .add_flex(Box::new(text), 1.);
    if index.is_multiple_of(2) {
        line = line.with_background(v.text_color.with_alpha(0.04));
    }
    Box::new(line)
}
