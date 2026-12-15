//! Transfer rates, operation counts, activity and latency share a sampling instant and a history window.
use super::*;
use crate::settings::Settings;
use agg_gui::widgets::WeightedWrapRow;

pub(super) fn ceiling(values: Vec<Reading<f32>>) -> f64 {
    let peak = values
        .into_iter()
        .filter_map(Reading::into_value)
        .filter(|v| v.is_finite())
        .fold(0.0f32, f32::max);
    let target = (f64::from(peak) * 1.05).max(0.1);
    let unit = 10f64.powf(target.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|n| n * unit)
        .find(|&n| n >= target)
        .unwrap_or(target)
}

pub(super) fn columns(d: &Device) -> usize {
    if matches!(d.id, Id::DiskRead(_)) && d.stats.len() <= 8 {
        3
    } else {
        4
    }
}

// ScrollView measures its child with unbounded height. Use the logical window
// height to share spare room between plots while retaining their compact minima.
fn spare_height(d: &Device, minimum: f64) -> f64 {
    let rows = stats::rows(&d.stats[2..], columns(d)).count();
    let meters = if d.link.is_some() { 70. } else { 0. };
    // Window chrome, device heading, subtitle, meter, margins and padding.
    let fixed = 256. + 73. * rows as f64 + meters;
    (agg_gui::widget::current_viewport().height.round() - fixed - minimum).max(0.)
}

pub(super) fn charts(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    d: &Device,
    cursor: &LinkedCursor,
) -> View {
    let v = current_visuals();
    let color = |channel| {
        if style.colored {
            ChannelPalette::for_look(v.is_dark()).color(channel)
        } else {
            v.text_color
        }
    };
    let text = |channel| {
        if style.colored {
            ink(channel)
        } else {
            v.text_color
        }
    };
    // Keep the swatch with its reading. Reserve space by series rather than
    // the current number of digits so that sampling cannot move the graph.
    let mut legend = WeightedWrapRow::new(if d.link.is_some() { 104. } else { 165. }, 21., 5.);
    for (i, (_, channel, name)) in d.traces.iter().enumerate() {
        let caption = if d.link.is_some() {
            f.tr(name).to_owned()
        } else {
            format!("{}  {}", f.tr(name), f.tr(&d.stats[i].1))
        };
        legend.push(
            Box::new(
                row()
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_gap(6.)
                    .add(line_key(color(*channel), i > 0 && style.dashed_overlay()))
                    .add(Box::new(
                        readout(f, style, caption, 13.)
                            .with_color(text(*channel))
                            .with_name(format!("stat-{name}")),
                    )),
            ),
            1.,
        );
    }
    let scale = style.history_label();
    legend.push(
        Box::new(
            label(f, &scale, 12.)
                .with_color(crate::theme::caption_color(&v))
                .with_h_anchor(HAnchor::STRETCH)
                .with_align(LabelAlign::Right)
                .with_ellipsis_if_clipped(true)
                .with_name("transfer-window")
                .with_tooltip(scale),
        ),
        if d.link.is_some() { 2.3 } else { 1.45 },
    );
    let disk = matches!(d.id, Id::DiskRead(_));
    let throughput = d
        .transfer_graph(data, style, f)
        .link_cursor(cursor, 0, None, None)
        .with_name(if disk {
            "disk-throughput-plot"
        } else {
            "network-throughput-plot"
        });
    let ops = operations(data, f, style, d, cursor);
    let Id::DiskRead(id) = &d.id else {
        if let Some((keys, plot)) = ops {
            // Let each legend wrap independently without shrinking the plots.
            let extra = spare_height(d, 290.) * 0.5;
            let body = FlexColumn::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_gap(6.)
                .add(Box::new(legend))
                .add(fixed(112. + extra, Box::new(throughput)))
                .add(keys)
                .add(fixed(94. + extra, plot));
            return Box::new(
                instrument_frame(color(d.channel), v.window_fill)
                    .with_fit_height(true)
                    .add(Box::new(body)),
            );
        }
        let body = column()
            .with_gap(6.)
            .add(Box::new(legend))
            .add_flex(Box::new(throughput), 1.);
        let height = if d.link.is_some() { 254. } else { 292. };
        return fixed(
            height + spare_height(d, height),
            instrument_card_on(body, color(d.channel), v.window_fill),
        );
    };
    let chart = |plot: DevicePlot, stack: bool| {
        let widget = plot.name.trim_end_matches("-plot");
        let title = f.tr(plot.title);
        let caption = Box::new(
            label(f, title, 13.)
                .with_color(v.text_color)
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_name(format!("{widget}-caption"))
                .with_tooltip(title),
        );
        let value = Box::new(
            readout(f, style, f.tr(&plot.reading), 14.)
                .with_name(widget)
                .with_color(text(plot.channel)),
        );
        // Reserve two lines for a row of three, even while values are short.
        // A new reading or an idle interval must not move the traces.
        let header: View = if stack {
            fixed(38., Box::new(column().with_gap(1.).add(caption).add(value)))
        } else {
            Box::new(row().add_flex(caption, 1.).add(value))
        };
        Box::new(
            column()
                .with_gap(4.)
                .add(header)
                .add_flex(Box::new(plot.graph.with_name(plot.name)), 1.),
        ) as View
    };
    let mut timing = disk_timing(data, f, style, id, cursor);
    let mut split = paired(data, f, style, Pair::Latency(id), cursor);
    // Drives without busy and queue counters have room beside the mean.
    if timing.len() <= 1 {
        timing.append(&mut split);
    }
    let lower_row = !timing.is_empty();
    let height = if ops.is_some() { 410. } else { 302. };
    let extra = spare_height(d, height);
    let share = (extra
        / (1 + usize::from(ops.is_some()) + usize::from(lower_row) + usize::from(!split.is_empty()))
            as f64)
        .floor();
    // A wrapped legend adds to the card's natural height instead of
    // taking space from the trace. Give unused plot space to throughput.
    let mut plot_height = if ops.is_some() { 109. } else { 119. };
    if !lower_row {
        plot_height += 132.;
    }
    let mut body = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(6.)
        .add(Box::new(legend))
        .add(fixed(plot_height + share, Box::new(throughput)));
    if let Some((keys, plot)) = ops {
        body = body.add(keys).add(fixed(85. + share, plot));
    }
    for plots in [timing, split].into_iter().filter(|row| !row.is_empty()) {
        let stack = plots.len() == 3;
        let minimum = if stack { 166. } else { 238. };
        let mut lower = WeightedWrapRow::new(minimum, 126. + share, 16.);
        for plot in plots {
            lower.push(chart(plot, stack), 1.);
        }
        body = body.add(Box::new(lower));
    }
    Box::new(
        instrument_frame(color(d.channel), v.window_fill)
            .with_fit_height(true)
            .add(Box::new(body)),
    )
}

pub(in crate::ui::pages) fn disk_timing(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    id: &str,
    cursor: &LinkedCursor,
) -> Vec<DevicePlot> {
    let visible = |key| {
        data.history()
            .get(&key)
            .filter(|h| h.values().rev().any(f32::is_finite))
    };
    let active = visible(Id::DiskActive(id.into()));
    let response = visible(Id::DiskResponse(id.into()));
    let pending = visible(Id::DiskInFlight(id.into()));
    let compact = active.is_some() && response.is_some() && pending.is_some();
    let graph = |channel| {
        TraceGraph::new(channel)
            .styled(style)
            .sampled(data.sampled_at)
    };
    let mut plots = Vec::new();
    if let Some(h) = active {
        plots.push(DevicePlot {
            channel: Channel::Disk,
            title: "Active time",
            name: "disk-activity-plot",
            reading: percent(h.latest().unwrap_or_default()),
            graph: graph(Channel::Disk)
                .percent_axes(f, false)
                .with_trace(Channel::Disk, Some(h), 100.)
                .inspect(f, &data.timeline, Some(h))
                .link_cursor(cursor, 2, Some(Box::new(percent)), None),
        });
    }
    if let Some(h) = response {
        let previous = ceiling(h.previous_window(style.columns(), style.regions()).0);
        let current = ceiling(style.visible(h));
        let ch = Channel::Network;
        plots.push(DevicePlot {
            channel: ch,
            title: if compact { "Latency" } else { "Response time" },
            name: "disk-response-plot",
            reading: latency(h.latest().unwrap_or_default()),
            graph: graph(ch)
                .response_axes(f, previous, current)
                .with_scale(ch, Some(h), previous, current)
                .inspect(f, &data.timeline, Some(h))
                .link_cursor(cursor, 3, Some(Box::new(latency)), None),
        });
    }
    if let Some(h) = pending {
        // At least four requests keep the integer axis ticks distinct.
        let previous = ceiling(h.previous_window(style.columns(), style.regions()).0).max(4.);
        let current = ceiling(style.visible(h)).max(4.);
        let ch = Channel::Memory;
        let count = |value: Reading<f32>| display(value, |n| format!("{n:.0}"));
        plots.push(DevicePlot {
            channel: ch,
            title: "In flight",
            name: "disk-in-flight-plot",
            reading: count(h.latest().unwrap_or_default()),
            graph: graph(ch)
                .count_axes(f, previous, current)
                .with_scale(ch, Some(h), previous, current)
                .inspect(f, &data.timeline, Some(h))
                .link_cursor(cursor, 4, Some(Box::new(count)), None),
        });
    }
    plots
}

/// Compare both directions on the same scale, including while it animates.
/// Never substitute an idle direction's missing latency with a zero.
pub(in crate::ui::pages) enum Pair<'a> {
    Latency(&'a str),
    Requests(&'a str),
    Packets(&'a str),
}

pub(in crate::ui::pages) fn paired(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    pair: Pair<'_>,
    cursor: &LinkedCursor,
) -> Vec<DevicePlot> {
    let format: fn(Reading<f32>) -> String = match pair {
        Pair::Latency(_) => latency,
        Pair::Requests(_) => request_size,
        Pair::Packets(_) => packet_size,
    };
    let (ids, channel, captions) = match pair {
        Pair::Latency(id) => (
            [
                Id::DiskReadLatency(id.into()),
                Id::DiskWriteLatency(id.into()),
            ],
            Channel::Disk,
            [
                ("Read latency", "disk-read-latency-plot"),
                ("Write latency", "disk-write-latency-plot"),
            ],
        ),
        Pair::Requests(id) => (
            [Id::DiskReadSize(id.into()), Id::DiskWriteSize(id.into())],
            Channel::Disk,
            [
                ("Avg read size", "disk-read-size-plot"),
                ("Avg write size", "disk-write-size-plot"),
            ],
        ),
        Pair::Packets(id) => (
            [Id::NetRxSize(id.into()), Id::NetTxSize(id.into())],
            Channel::Network,
            [
                ("Avg packet in", "packet-in-size-plot"),
                ("Avg packet out", "packet-out-size-plot"),
            ],
        ),
    };
    let [Some(read), Some(write)] = ids.each_ref().map(|key| data.history().get(key)) else {
        return Vec::new();
    };
    if ![read, write]
        .iter()
        .any(|h| h.values().rev().any(f32::is_finite))
    {
        return Vec::new();
    }
    let latency = matches!(pair, Pair::Latency(_));
    let limit = |prior| {
        let values = [read, write].into_iter().flat_map(|h| {
            if prior {
                h.previous_window(style.columns(), style.regions()).0
            } else {
                style.visible(h)
            }
        });
        if latency {
            ceiling(values.collect())
        } else {
            // Round byte axes to powers of two so 4 KB requests sit
            // on a familiar scale even when the other direction is idle.
            let peak = values.filter_map(Reading::into_value).fold(1f32, f32::max);
            f64::from(peak).log2().ceil().exp2()
        }
    };
    let (old, new) = (limit(true), limit(false));
    [read, write]
        .into_iter()
        .zip([channel, Channel::Thermals])
        .zip(captions)
        .enumerate()
        .map(|(i, ((h, channel), (title, name)))| {
            let graph = TraceGraph::new(channel)
                .styled(style)
                .sampled(data.sampled_at);
            let graph = if latency {
                graph.response_axes(f, old, new)
            } else {
                graph.byte_axes(f, old, new)
            };
            DevicePlot {
                title,
                name,
                channel,
                reading: format(h.latest().unwrap_or_default()),
                graph: graph
                    .with_scale(channel, Some(h), old, new)
                    .inspect(f, &data.timeline, Some(h))
                    .link_cursor(cursor, 5 + i, Some(Box::new(format)), None),
            }
        })
        .collect()
}

fn request_size(value: Reading<f32>) -> String {
    display(value, |n| crate::format::format_bytes(n.round() as u64))
}

fn packet_size(value: Reading<f32>) -> String {
    display(value, |n| crate::format::packet_bytes(n.round() as u64))
}

fn latency(value: Reading<f32>) -> String {
    display(value, |ms| format!("{ms:.2} ms"))
}

pub(in crate::ui::pages) struct EventRates {
    pub graph: TraceGraph,
    pub labels: [&'static str; 2],
    pub values: [String; 2],
    pub plot_id: &'static str,
}

pub(in crate::ui::pages) fn event_rates(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    d: &Device,
    cursor: &LinkedCursor,
) -> Option<EventRates> {
    let (keys, labels, rates, plot_id) = match &d.id {
        Id::DiskRead(id) => (
            [Id::DiskReadIops(id.clone()), Id::DiskWriteIops(id.clone())],
            ["Read IOPS", "Write IOPS"],
            data.latest()
                .and_then(|s| s.disk(id))
                .and_then(|disk| disk.iops),
            "disk-iops-plot",
        ),
        Id::NetRx(id) => (
            [Id::NetRxPackets(id.clone()), Id::NetTxPackets(id.clone())],
            ["Packets in/s", "Packets out/s"],
            data.latest()
                .and_then(|s| s.network(id))
                .and_then(|net| net.packets)
                .map(|p| p.per_second),
            "network-packets-plot",
        ),
        _ => return None,
    };
    let rates = rates.unwrap_or_default();
    let history = data.history();
    let pair = [history.get(&keys[0])?, history.get(&keys[1])?];
    let limit = |prior| {
        ceiling(
            pair.into_iter()
                .flat_map(|h| {
                    if prior {
                        h.previous_window(style.columns(), style.regions()).0
                    } else {
                        style.visible(h)
                    }
                })
                .collect(),
        )
    };
    let (old, new) = (limit(true), limit(false));
    let mut graph = TraceGraph::new(d.channel)
        .styled(style)
        .sampled(data.sampled_at)
        .event_rate_axes(f, old, new);
    for (i, h) in pair.into_iter().enumerate() {
        graph = graph.with_scale(d.traces[i].1, Some(h), old, new);
    }
    Some(EventRates {
        graph: graph
            .inspect(f, &data.timeline, Some(pair[0]))
            .count_labels(labels)
            .link_cursor(cursor, 1, None, None),
        labels,
        values: rates.map(|rate| display(rate, |n| format!("{n:.1}"))),
        plot_id,
    })
}

fn operations(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    d: &Device,
    cursor: &LinkedCursor,
) -> Option<(View, View)> {
    let EventRates {
        graph,
        labels,
        values,
        plot_id,
    } = event_rates(data, f, style, d, cursor)?;
    let mut legend = WeightedWrapRow::new(232., 21., 5.);
    for (i, name) in labels.iter().enumerate() {
        let channel = d.traces[i].1;

        let color = if style.colored {
            ink(channel)
        } else {
            current_visuals().text_color
        };
        let value = &values[i];
        legend.push(
            Box::new(
                row()
                    .with_v_anchor(VAnchor::STRETCH)
                    .with_gap(6.)
                    .add(line_key(color, i > 0 && style.dashed_overlay()))
                    .add(Box::new(label(f, f.tr(name), 13.).with_color(color)))
                    .add(Box::new(
                        readout(f, style, f.tr(value), 13.)
                            .with_color(color)
                            .with_name(format!("stat-{name}")),
                    )),
            ),
            1.,
        );
    }
    let plot = graph.with_name(plot_id);
    Some((Box::new(legend), Box::new(plot)))
}
