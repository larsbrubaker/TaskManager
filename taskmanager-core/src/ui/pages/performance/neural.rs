//! An aggregate ANE watt reading belongs beside residency only on a
//! single-engine machine. Never infer power from the activity percentage.
use super::*;
use crate::{settings::Settings, telemetry::SensorKind};

impl Device {
    pub fn npu_graph(
        &self,
        data: &TelemetryState,
        style: Settings,
        fonts: &Fonts,
        cursor: &LinkedCursor,
    ) -> TraceGraph {
        self.graph(data, style)
            .percent_axes(fonts, false)
            .inspect(fonts, &data.timeline, data.history().get(&self.id))
            .link_cursor(cursor, 0, Some(Box::new(percent)), None)
    }
}

pub(in crate::ui::pages) fn power_plot(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    cursor: &LinkedCursor,
) -> Option<DevicePlot> {
    const SENSOR: &str = "ane/power";
    let machine = data.machine();
    if machine.npus.len() != 1
        || !machine
            .sensors
            .iter()
            .any(|s| s.id == SENSOR && s.kind == SensorKind::Power)
    {
        return None;
    }
    let id = Id::Sensor(SENSOR.into());
    let history = data.history().get(&id)?;
    history.values().next()?;
    let old = devices::power_ceiling(data, &id, style, true);
    let new = devices::power_ceiling(data, &id, style, false);
    let channel = Channel::Energy;
    let watts = |r| display(r, |v: f32| format!("{v:.2} W"));
    let value = watts(history.latest().unwrap_or(Reading::Unavailable));
    let graph = TraceGraph::new(channel)
        .styled(style)
        .sampled(data.sampled_at)
        .watt_axes(f, old, new)
        .with_scale(channel, Some(history), old, new)
        .inspect(f, &data.timeline, Some(history))
        .link_cursor(cursor, 1, Some(Box::new(watts)), None);
    Some(DevicePlot {
        title: "Power draw",
        name: "npu-power-plot",
        channel,
        graph,
        reading: value,
    })
}

pub(super) fn power(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    cursor: &LinkedCursor,
) -> Option<View> {
    let plot = power_plot(data, f, style, cursor)?;
    let channel = plot.channel;
    let color = if style.colored {
        ink(channel)
    } else {
        current_visuals().text_color
    };
    let header = row()
        .add_flex(
            Box::new(
                label(f, f.tr(plot.title), 13.)
                    .with_color(color)
                    .with_h_anchor(HAnchor::STRETCH),
            ),
            1.,
        )
        .add(Box::new(
            readout(f, style, f.tr(&plot.reading), 14.)
                .with_color(color)
                .with_name("npu-watts"),
        ));
    let graph = plot.graph.with_name(plot.name);
    Some(fixed(
        148.,
        Box::new(
            column()
                .with_gap(4.)
                .add(Box::new(header))
                .add_flex(Box::new(graph), 1.),
        ),
    ))
}
