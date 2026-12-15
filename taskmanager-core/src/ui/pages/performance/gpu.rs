//! Align the adapter, allocation and engine graphs by sample age. Each
//! allocation chart has its own fitted byte axis, independent of utilization.
use super::*;
use crate::{format::format_bytes, settings::Settings};

pub(super) fn overview(
    data: &TelemetryState,
    fonts: &Fonts,
    style: Settings,
    device: &Device,
    id: &str,
    cursor: &LinkedCursor,
    height: f64,
) -> View {
    let panel = |plot: DevicePlot| -> View {
        let DevicePlot {
            title,
            channel,
            graph,
            name,
            reading,
        } = plot;
        let heading = label(fonts, fonts.tr(title), 13.)
            .with_color(if style.colored {
                ink(channel)
            } else {
                current_visuals().text_color
            })
            .with_h_anchor(HAnchor::STRETCH)
            .with_ellipsis_if_clipped(true)
            .with_tooltip(fonts.tr(title));
        let mut header = row().with_gap(4.).add_flex(Box::new(heading), 1.);
        if channel == Channel::Memory {
            let value = readout(fonts, style, fonts.tr(&reading), 12.)
                .with_name(format!("{name}-reading"))
                .with_tooltip(format!("{} · {}", fonts.tr(title), fonts.tr(&reading)));
            header = header.add(Box::new(value));
        }
        Box::new(
            column()
                .with_gap(4.)
                .add(Box::new(header))
                .add_flex(Box::new(graph.with_name(name)), 1.),
        )
    };
    let mut row = agg_gui::widgets::WeightedWrapRow::new(130., height, 10.);
    for plot in plots(data, fonts, style, device, id, cursor) {
        row.push(panel(plot), 1.);
    }
    Box::new(row)
}

pub(in crate::ui::pages) fn utilization(
    data: &TelemetryState,
    fonts: &Fonts,
    style: Settings,
    device: &Device,
    cursor: &LinkedCursor,
) -> DevicePlot {
    let utilization = device
        .graph(data, style)
        .percent_axes(fonts, false)
        .inspect(fonts, &data.timeline, data.history().get(&device.id))
        .link_cursor(cursor, 0, Some(Box::new(percent)), None);
    DevicePlot {
        title: device.traces[0].2,
        name: "gpu-util-plot",
        channel: device.channel,
        graph: utilization,
        reading: device.value.clone(),
    }
}

pub(in crate::ui::pages) fn preview(
    data: &TelemetryState,
    fonts: &Fonts,
    style: Settings,
    device: &Device,
    id: &str,
    cursor: &LinkedCursor,
) -> Vec<DevicePlot> {
    let mut charts = plots(data, fonts, style, device, id, cursor);
    if let Some(gpu) = data.latest().and_then(|s| s.gpu(id)) {
        for plot in &mut charts {
            if let Some(pool) = Allocation::read(gpu, plot.title) {
                plot.reading = pool.text();
            }
        }
    }
    charts
}

fn plots(
    data: &TelemetryState,
    fonts: &Fonts,
    style: Settings,
    device: &Device,
    id: &str,
    cursor: &LinkedCursor,
) -> Vec<DevicePlot> {
    let mut plots = vec![utilization(data, fonts, style, device, cursor)];
    let split = data.latest().and_then(|s| s.gpu(id)).map_or_else(
        || data.history().get(&Id::GpuShared(id.into())).is_some(),
        |gpu| gpu.shared_used.is_some(),
    );
    let primary = if split {
        (
            Id::GpuDedicated(id.into()),
            "Dedicated",
            "gpu-dedicated-plot",
        )
    } else {
        (Id::GpuMemory(id.into()), "Memory in use", "gpu-memory-plot")
    };
    for (index, (key, title, name)) in [
        primary,
        (Id::GpuShared(id.into()), "Shared memory", "gpu-shared-plot"),
    ]
    .into_iter()
    .take(if split { 2 } else { 1 })
    .enumerate()
    {
        let Some(history) = data.history().get(&key) else {
            continue;
        };
        let mut graph = TraceGraph::new(Channel::Memory)
            .styled(style)
            .memory_axes(fonts)
            .sampled(data.sampled_at);
        if graph
            .fit_nonnegative(history, (1u64 << 26) as f64)
            .is_none()
        {
            continue;
        }
        let bytes = |r: Reading<f32>| display(r, |n| format_bytes(n.round() as u64));
        let graph = graph
            .inspect(fonts, &data.timeline, Some(history))
            .link_cursor(cursor, index + 1, Some(Box::new(bytes)), None);
        plots.push(DevicePlot {
            title,
            name,
            channel: Channel::Memory,
            graph,
            reading: bytes(history.latest().unwrap_or_default()),
        });
    }
    plots
}

/// Keep the two memory pools independent. A fitted trace can fill its
/// plot at a few MB, so show the share of the actual limit separately.
#[derive(Clone, Copy)]
struct Allocation {
    used: Reading<u64>,
    limit: u64,
    key: &'static str,
}

impl Allocation {
    fn read(gpu: &crate::telemetry::GpuSample, title: &str) -> Option<Self> {
        let shared = gpu.shared_used?;
        let (used, limit, key) = match title {
            "Dedicated" => (gpu.memory_used, gpu.memory_total.into_value()?, "dedicated"),
            "Shared memory" => (shared, gpu.shared_limit?, "shared"),
            _ => return None,
        };
        (limit > 0).then_some(Self { used, limit, key })
    }

    fn level(self) -> Reading<f32> {
        // Inconsistent driver readings remain visible in bytes. Never
        // paint a full bar for a counter that exceeds its reported pool.
        self.used
            .into_value()
            .filter(|n| *n <= self.limit)
            .map(|n| (100. * n as f64 / self.limit as f64) as f32)
            .into()
    }

    fn text(self) -> String {
        let usage = self
            .used
            .into_value()
            .map_or_else(|| "—".into(), format_bytes);
        format!("{usage} / {}", format_bytes(self.limit))
    }
}

pub(super) fn allocation_card(
    data: &TelemetryState,
    sample: &crate::telemetry::GpuSample,
    title: &str,
    f: &Fonts,
    style: Settings,
) -> Option<View> {
    let pool = Allocation::read(sample, title)?;
    let previous = data
        .previous
        .as_ref()
        .and_then(|s| s.gpu(&sample.id))
        .and_then(|g| Allocation::read(g, title))
        .filter(|p| p.limit == pool.limit)
        .map(Allocation::level)
        .unwrap_or_default();
    let level = pool.level();
    let v = current_visuals();
    let ink = if style.colored {
        ink(Channel::Memory)
    } else {
        v.text_color
    };
    let tip = format!("{} · {}", f.tr(title), pool.text());
    let heading = row()
        .with_gap(4.)
        .add_flex(
            Box::new(
                label(f, f.tr(title), 11.5)
                    .with_color(crate::theme::caption_color(&v))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(&tip),
            ),
            1.,
        )
        .add(Box::new(
            readout(
                f,
                style,
                level.into_value().map_or_else(
                    || "—".into(),
                    |n| crate::ui::pages::devices::link_percent(Reading::Value(n)),
                ),
                12.,
            )
            .with_name(format!("gpu-{}-percent", pool.key))
            .with_color(ink)
            .with_tooltip(&tip),
        ));
    let value = readout(f, style, pool.text(), 13.)
        .with_name(format!("stat-{title}"))
        .with_h_anchor(HAnchor::STRETCH)
        .with_ellipsis_if_clipped(true)
        .with_tooltip(&tip);
    let bar = Display::meter(Channel::Memory, level, false)
        .with_meter_color(ink)
        .with_sample_transition(previous, style.motion, data.sampled_at)
        .with_name(format!("gpu-{}-meter", pool.key))
        .with_tooltip(tip);
    let pair = column()
        .with_padding(7.)
        .with_gap(1.)
        .add(Box::new(heading))
        .add(Box::new(value))
        .add(Box::new(bar));
    Some(Box::new(
        Container::new()
            .with_background(v.window_fill)
            .with_corner_radius(7.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(pair)),
    ))
}
