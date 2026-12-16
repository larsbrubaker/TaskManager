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
    Some(power_chart(f, style, plot, 148.))
}

pub(super) fn power_chart(f: &Fonts, style: Settings, plot: DevicePlot, height: f64) -> View {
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
    fixed(
        height,
        Box::new(
            column()
                .with_gap(4.)
                .add(Box::new(header))
                .add_flex(Box::new(graph), 1.),
        ),
    )
}

// Numbered cells represent inventory only. Never color individual cells by
// aggregate activity, or let an untrusted recording allocate unlimited rows.
pub(super) fn core_grid(f: &Fonts, style: Settings, cores: u32) -> Option<View> {
    if !(1..=64).contains(&cores) {
        return None;
    }
    let v = current_visuals();
    let color = if style.colored {
        ink(Channel::Npu)
    } else {
        v.text_color
    };
    let mut grid = column().with_gap(6.);
    let rows = cores.div_ceil(4);
    for r in 0..rows {
        let mut strip = row().with_gap(6.).with_v_anchor(VAnchor::STRETCH);
        for i in 1..=4 {
            let n = 4 * r + i;
            let mut tile = Container::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH);
            if n <= cores {
                let number = readout(f, style, format!("{n:02}"), 16.)
                    .with_color(color)
                    .with_align(LabelAlign::Center)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name(format!("npu-core-{n}"));
                tile = tile
                    .with_background(v.window_fill.lerp(color, 0.065))
                    .with_border(v.window_fill.lerp(color, 0.24), 1.)
                    .with_corner_radius(7.)
                    .with_padding(9.)
                    .add(Box::new(
                        row()
                            .with_v_anchor(VAnchor::STRETCH)
                            .add_flex(Box::new(number), 1.),
                    ));
            }
            strip = strip.add_flex(Box::new(tile), 1.);
        }
        grid = grid.add_flex(Box::new(strip), 1.);
    }
    Some(fixed(16. + 50. * f64::from(rows), card(grid)))
}
