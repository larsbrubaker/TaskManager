//! A retained tree controls expansion, keyboard navigation and scrolling.
//! The three value columns use the same row rectangles as the tree.
use super::{performance::fixed, *};
use crate::{
    fonts::fa,
    state::diagnostics::Diagnostics,
    telemetry::{PowerSource, SensorKind},
};
use agg_gui::{
    widgets::{NodeGlyph, NodeIcon, TreeView},
    DrawCtx, Event, EventResult, Rebuilder, Rect, Size, WidgetBase,
};

const HEADER: f64 = 32.;
const HEIGHT: f64 = 28.;
pub(super) fn build(state: &AppState, fonts: &Fonts, toolbar: View) -> View {
    let (key, s, f) = (state.clone(), state.clone(), fonts.clone());
    let status = Rebuilder::new(
        move || {
            key.diagnostics()
                .version
                .wrapping_add(key.settings_version())
        },
        move || summary(&s, &f, false),
    )
    .with_h_anchor(HAnchor::STRETCH);
    Box::new(
        column()
            .with_padding(14.)
            .add(fixed(36., toolbar))
            .add(Box::new(status))
            .add_flex(Box::new(Sensors::new(state, fonts)), 1.),
    )
}

pub(super) fn summary(state: &AppState, f: &Fonts, energy: bool) -> View {
    let data = state.telemetry();
    let Some(p) = data.as_ref().and_then(|d| d.latest()).map(|s| &s.power) else {
        return Box::new(label(f, f.tr("Waiting for sensor readings…"), 14.));
    };
    // Reserve the wider source label even on battery. Plugging in should
    // never push the ranking or sensor list down by a row.
    let size = if energy { 15. } else { 19. };
    let minimum = ["AC power", "Battery"]
        .into_iter()
        .map(|text| {
            let mut value = readout(f, state.settings(), f.tr(text), size);
            value.layout(Size::new(f64::MAX, 70.)).width.ceil() + 22.
        })
        .fold(if energy { 102. } else { 145. }, f64::max);
    let mut cards = agg_gui::widgets::WeightedWrapRow::new(minimum, 70., 8.);
    let mut count = 0;
    for (id, title, value, ch, icon) in [
        (
            "source",
            "Power source",
            p.source.map(|s| {
                match s {
                    PowerSource::Ac => "AC power",
                    PowerSource::Battery => "Battery",
                }
                .to_owned()
            }),
            Channel::Energy,
            fa::PLUG,
        ),
        (
            "charge",
            "Battery charge",
            p.battery_pct.map(|v| format!("{v:.1}%")),
            Channel::Cpu,
            fa::BATTERY_FULL,
        ),
        (
            "draw",
            "System power",
            if energy {
                Reading::Unsupported
            } else {
                p.system_w.map(|v| format!("{v:.1} W"))
            },
            Channel::Energy,
            fa::BOLT,
        ),
        (
            "mode",
            "Energy saver",
            p.low_power_mode
                .map(|on| if on { "On" } else { "Off" }.to_owned())
                .into(),
            Channel::Memory,
            fa::BOLT,
        ),
        (
            "thermal",
            "Thermal state",
            p.thermal_state.map(|v| format!("{v:?}")),
            Channel::Thermals,
            fa::THERMOMETER_HALF,
        ),
    ] {
        let Reading::Value(value) = value else {
            continue;
        };
        let short = match id {
            "source" => "Source",
            "charge" => "Charge",
            "draw" => "Power",
            "mode" => "Saver",
            _ => "Thermal",
        };
        let caption = |name: &str| -> View {
            Box::new(
                label(f, f.tr(name), if energy { 12. } else { 13. })
                    .with_name(format!("power-{id}-title"))
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(f.tr(title))
                    .with_dim(true),
            )
        };
        let heading = row()
            .with_gap(6.)
            .add(Box::new(
                label(f, icon.to_string(), 13.).with_color(ink(ch)),
            ))
            .add_flex(ranking::caption(caption(title), caption(short)), 1.);
        let panel = card(
            column().with_gap(2.).add(Box::new(heading)).add(Box::new(
                readout(f, state.settings(), f.tr(&value), size)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(f.tr(&value))
                    .with_color(ink(ch))
                    .with_name(format!("power-{id}")),
            )),
        );
        let panel = if id == "draw" {
            link(state, SeriesId::SystemPower, panel, "open-energy")
        } else if id == "thermal"
            && data.as_ref().is_some_and(|d| {
                d.machine()
                    .sensors
                    .iter()
                    .any(|s| s.kind == SensorKind::Temperature)
            })
        {
            link(state, SeriesId::Hotspot, panel, "open-thermals")
        } else {
            panel
        };
        cards.push(panel, 1.);
        count += 1;
    }
    if count == 0 {
        Box::new(agg_gui::SizedBox::new().with_height(0.))
    } else {
        Box::new(cards)
    }
}

fn section(key: &str) -> &'static str {
    let name = key.strip_prefix("sensor/").unwrap_or(key);
    match name.split('/').next().unwrap_or_default() {
        "1" => "Battery",
        "2" | "3" | "4" | "5" | "6" | "cpu" => "CPU",
        "gpu" => "GPU",
        "media" => "Media engines",
        "ane" => "Neural Engine",
        "disk" | "disk0" => "Storage",
        _ => "System",
    }
}

struct Sensors {
    base: WidgetBase,
    bounds: Rect,
    children: Vec<View>,
    state: AppState,
    fonts: Fonts,
    keys: Vec<String>,
    next_frame: Option<web_time::Instant>,
    rows: Vec<(usize, String, Channel, &'static str)>,
}
impl Sensors {
    fn new(state: &AppState, fonts: &Fonts) -> Self {
        Self {
            base: WidgetBase::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH)
                .with_name("sensor-table"),
            bounds: Rect::default(),
            children: vec![],
            state: state.clone(),
            fonts: fonts.clone(),
            keys: vec![],
            next_frame: None,
            rows: vec![],
        }
    }
    fn populate(&mut self, d: &Diagnostics) {
        use SensorKind::*;
        if !self.children.is_empty() && self.keys.iter().eq(d.sensors.keys()) {
            return;
        }
        self.keys = d.sensors.keys().cloned().collect();
        self.rows.clear();
        let data = self.state.telemetry();
        let machine = data.as_ref().map(|d| d.machine());
        let host = machine
            .and_then(|m| m.machine_name.value())
            .map_or(self.fonts.tr("Computer"), String::as_str);
        let mut tree = TreeView::new(self.fonts.ui.clone())
            .with_icon_font(self.fonts.icons.clone())
            .with_font_size(14.)
            .with_row_height(HEIGHT)
            .with_indent_width(19.)
            .with_toggle_on_row_click()
            .with_enter_toggles_expansion(true);
        let root = tree.add_root(host, NodeIcon::Folder);
        tree.set_node_icon_glyph(
            root,
            Some(NodeGlyph::new(fa::DESKTOP, current_visuals().accent)),
        );
        tree.expand(root);
        for (title, icon) in [
            ("CPU", fa::MICROCHIP),
            ("GPU", fa::TELEVISION),
            ("Media engines", fa::CUBE),
            ("Neural Engine", fa::CUBES),
            ("Storage", fa::HDD_O),
            ("Battery", fa::BATTERY_FULL),
            ("System", fa::LAPTOP),
        ] {
            let mut device = None;
            for (kind, group, unit, ch, glyph) in [
                (
                    Temperature,
                    "Temperatures",
                    "°C",
                    Channel::Thermals,
                    fa::THERMOMETER_HALF,
                ),
                (Power, "Power", "W", Channel::Energy, fa::BOLT),
                (
                    Utilization,
                    if title == "Battery" {
                        "Charge"
                    } else {
                        "Utilization"
                    },
                    "%",
                    Channel::Cpu,
                    fa::TACHOMETER,
                ),
                (Clock, "Clocks", "MHz", Channel::Kernel, fa::CLOCK_O),
                (
                    Residency,
                    "Time above VMIN",
                    "%",
                    Channel::Disk,
                    fa::CLOCK_O,
                ),
                (Fan, "Fans", "RPM", Channel::Network, fa::COG),
                (Voltage, "Voltage", "V", Channel::Energy, fa::PLUG),
            ] {
                let mut branch = None;
                for (key, r) in &d.sensors {
                    if section(key) != title || r.kind != kind {
                        continue;
                    }
                    // Demo devices expose both the aggregate and its named source.
                    if (key == "sensor/cpu/smc-hotspot"
                        && d.sensors.get("3").is_some_and(|v| v.current.is_value()))
                        || (key == "sensor/cpu/power"
                            && d.sensors.get("4").is_some_and(|v| v.current.is_value()))
                        || (key == "sensor/system/power"
                            && d.sensors.get("0").is_some_and(|v| v.current.is_value()))
                    {
                        continue;
                    }
                    let parent = *device.get_or_insert_with(|| {
                        let id = tree.add_child(root, self.fonts.tr(title), NodeIcon::Folder);
                        tree.set_node_icon_glyph(
                            id,
                            Some(NodeGlyph::new(icon, current_visuals().text_color)),
                        );
                        tree.expand(id);
                        id
                    });
                    let node = *branch.get_or_insert_with(|| {
                        let id = tree.add_child(parent, self.fonts.tr(group), NodeIcon::Folder);
                        tree.set_node_icon_glyph(id, Some(NodeGlyph::new(glyph, ink(ch))));
                        tree.expand(id);
                        id
                    });
                    let name = key
                        .strip_prefix("sensor/")
                        .and_then(|id| machine?.sensor(id))
                        .map_or(r.name.as_str(), |info| info.name.as_str());
                    let logical;
                    let name = if key.starts_with("sensor/cpu/residency/")
                        || key.starts_with("sensor/system/fan-")
                        || key.ends_with("/smc-hotspot")
                    {
                        self.fonts.tr(name)
                    } else if key.starts_with("sensor/") {
                        name
                    } else if let Some((gpu, engine)) = name
                        .split_once(" · ")
                        .filter(|(gpu, _)| gpu.starts_with("GPU "))
                    {
                        logical = format!("{gpu} · {}", self.fonts.tr(engine));
                        &logical
                    } else if let Some(i) = name.strip_prefix("Logical CPU ") {
                        logical = format!("{} {i}", self.fonts.tr("Logical CPU"));
                        &logical
                    } else {
                        self.fonts.tr(name)
                    };
                    let id = tree.add_child(node, name, NodeIcon::File);
                    tree.set_node_icon_glyph(
                        id,
                        Some(NodeGlyph::new(fa::CIRCLE, ink(ch).with_alpha(0.5))),
                    );
                    tree.set_node_tooltip(id, Some(name.to_string()));
                    self.rows.push((id, key.clone(), ch, unit));
                }
            }
        }
        // A newly measured sensor changes the shape of the tree. Preserve
        // collapsed branches by device and group, independent of row indices.
        if let Some(old) = self
            .children
            .first()
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<TreeView>())
        {
            tree.set_scroll_offset(old.scroll_offset());
            for node in old
                .nodes
                .iter()
                .filter(|n| !n.is_expanded && matches!(n.icon, NodeIcon::Folder))
            {
                let parent = node.parent.map(|p| &old.nodes[p].label);
                if let Some(i) = tree.nodes.iter().position(|n| {
                    n.label == node.label && n.parent.map(|p| &tree.nodes[p].label) == parent
                }) {
                    tree.collapse(i);
                }
            }
        }
        self.children = vec![Box::new(tree)];
    }
}

fn text(ctx: &mut dyn DrawCtx, x: f64, y: f64, value: &str, right: bool) {
    if let Some(m) = ctx.measure_text(value) {
        ctx.fill_text(
            value,
            if right { x - m.width } else { x },
            y + m.centered_baseline_y(0.),
        );
    }
}

impl Widget for Sensors {
    fn type_name(&self) -> &'static str {
        "SensorTree"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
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
        let state = self.state.clone();
        let live = state.diagnostics();
        let replay = state.replay_sensors();
        self.populate(replay.as_deref().unwrap_or(&live));
        let child = &mut self.children[0];
        let h = (size.height - HEADER).max(0.);
        child.layout(Size::new(size.width, h));
        child.set_bounds(Rect::new(0., 0., size.width, h));
        size
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn needs_draw(&self) -> bool {
        self.next_frame.is_some_and(|t| agg_gui::clock::now() >= t)
            || self.children.iter().any(|child| child.needs_draw())
    }

    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        crate::ui::instruments::transition::earliest_frame(self.next_frame, &self.children)
    }
    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        let Some(tree) = self.children[0]
            .as_any_mut()
            .and_then(|a| a.downcast_mut::<TreeView>())
        else {
            return;
        };
        let v = ctx.visuals();
        let style = self.state.settings();
        let h = tree.bounds().height;
        let width = self.bounds.width - 26.;
        let step = (width * 0.18).min(205.);
        let xs = [width - 2. * step, width - step, width];
        ctx.set_font(self.fonts.ui.clone());
        ctx.set_fill_color(crate::theme::caption_color(&v));
        ctx.set_font_size(13.);
        text(ctx, 12., h + HEADER / 2., "Sensor", false);
        for (x, title) in xs.into_iter().zip(["Current", "Minimum", "Maximum"]) {
            text(ctx, x, h + HEADER / 2., self.fonts.tr(title), true);
        }
        ctx.save();
        ctx.clip_rect(0., 0., self.bounds.width, h);
        ctx.set_font(self.fonts.display(style));
        ctx.set_font_size(14.);
        let live = self.state.diagnostics();
        let replay = self.state.replay_sensors();
        let d = replay.as_deref().unwrap_or(&live);
        let sampled = self.state.telemetry().and_then(|data| data.sampled_at);
        self.next_frame = None;
        let mut progress = None;
        for (id, key, ch, unit) in &self.rows {
            let Some(rect) = tree.node_row_rect(*id) else {
                continue;
            };
            if rect.y >= h || rect.y + HEIGHT <= 0. {
                continue;
            }
            let Some(sensor) = d.sensors.get(key) else {
                continue;
            };
            let fmt = |n: f32| {
                if sensor.kind == SensorKind::Temperature {
                    crate::format::format_temperature(n.into(), style.temperature)
                } else {
                    format!("{n:.1} {unit}")
                }
            };
            let values = [
                display(sensor.current, fmt),
                sensor.range.map_or("—".into(), |v| fmt(v.0)),
                sensor.range.map_or("—".into(), |v| fmt(v.1)),
            ];
            let left = width - 3. * step;
            ctx.set_fill_color(v.window_fill);
            ctx.begin_path();
            ctx.rect(left, rect.y, rect.width - left, HEIGHT);
            ctx.fill();
            if matches!(sensor.kind, SensorKind::Utilization | SensorKind::Residency) {
                if let Reading::Value(now) = sensor.current {
                    let mut level = f64::from(now);
                    if let (Some(at), Reading::Value(old)) = (sampled, sensor.previous) {
                        if old != now {
                            let t = *progress.get_or_insert_with(|| {
                                let mut slide = crate::ui::instruments::transition::Transition::at(
                                    0.,
                                    1.,
                                    style.motion,
                                    at,
                                );
                                let t = slide.tick();
                                self.next_frame = slide.deadline();
                                t
                            });
                            level = f64::from(old) + (level - f64::from(old)) * t;
                        }
                    }
                    let bar = step - 82.;
                    if bar > 30. {
                        for (length, alpha) in
                            [(bar, 0.13), (bar * (level / 100.).clamp(0., 1.), 0.83)]
                        {
                            if length <= 0. {
                                continue;
                            }
                            ctx.set_fill_color(ink(*ch).with_alpha(alpha));
                            ctx.begin_path();
                            ctx.rounded_rect(
                                left + 5.,
                                rect.y + HEIGHT / 2. - 2.,
                                length,
                                4.,
                                2f64.min(length / 2.),
                            );
                            ctx.fill();
                        }
                    }
                }
            }
            for (index, value) in values.iter().enumerate() {
                ctx.set_fill_color(if index == 0 && sensor.current.is_value() {
                    ink(*ch)
                } else {
                    crate::theme::caption_color(&v)
                });
                text(ctx, xs[index], rect.y + HEIGHT / 2., value, true);
            }
        }
        ctx.restore();
    }
}
