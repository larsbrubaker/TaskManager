//! Transfer rates, operation counts, activity and latency share a sampling instant and a history window.
mod paired;
use super::*;
use crate::settings::Settings;
use agg_gui::widgets::WeightedWrapRow;
pub(in crate::ui::pages) use paired::{paired, Pair};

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

// At minimum window size keep both transfer plots above the status bar.
pub(super) fn compact() -> bool {
    narrow() && agg_gui::widget::current_viewport().height < 710.
}

// At this width the full translated packet-size tab would clip the last button.
pub(super) fn narrow() -> bool {
    agg_gui::widget::current_viewport().width < 980.
}

// ScrollView measures its child with unbounded height. Use the logical window
// height to share spare room between plots while retaining their compact minima.
fn spare_height(d: &Device, minimum: f64) -> f64 {
    let rows = stats::rows(&d.stats[2..], stats::COLUMNS).count();
    // Keep the optional error/retry totals below the fold on full
    // storage dashboards. Their extra row must not shrink every plot.
    let rows = if matches!(d.id, Id::DiskRead(_)) {
        rows.min(3)
    } else {
        rows
    };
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
    views: &Views,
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
    let ops = operations(data, f, style, d, cursor, views);
    let Id::DiskRead(id) = &d.id else {
        if let Some((keys, plot)) = ops {
            // Let each legend wrap independently without shrinking the plots.
            let extra = spare_height(d, 290.) * 0.5;
            let body = FlexColumn::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_gap(6.)
                .add(Box::new(legend))
                .add(fixed(
                    (if compact() { 90. } else { 112. }) + extra,
                    Box::new(throughput),
                ))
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
    let mut split = disk_latency(data, f, style, id, cursor);
    // Drives without busy and queue counters have room beside the mean.
    if timing.len() + split.len() <= 3 {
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
    let mut plot_height = if compact() && ops.is_some() {
        90.
    } else if ops.is_some() {
        109.
    } else {
        119.
    };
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

/// Keep interval averages beside completed-request latency. The instantaneous
/// in-flight count uses a separate integer scale and can be zero during bursts.
pub(in crate::ui::pages) fn disk_latency(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    id: &str,
    cursor: &LinkedCursor,
) -> Vec<DevicePlot> {
    let mut plots = paired(data, f, style, Pair::Latency(id), cursor);
    if let Some(h) = data
        .history()
        .get(&Id::DiskQueueDepth(id.into()))
        .filter(|h| h.values().rev().any(f32::is_finite))
    {
        let old = ceiling(h.previous_window(style.columns(), style.regions()).0);
        let new = ceiling(style.visible(h));
        let channel = Channel::Memory;
        let depth = |v: Reading<f32>| {
            display(v, |n| {
                if n > 0. && n < 0.005 {
                    "<0.01".into()
                } else {
                    format!("{n:.2}")
                }
            })
        };
        plots.push(DevicePlot {
            title: "Avg queue depth",
            name: "disk-queue-plot",
            channel,
            reading: depth(h.latest().unwrap_or_default()),
            graph: TraceGraph::new(channel)
                .styled(style)
                .sampled(data.sampled_at)
                .event_rate_axes(f, old, new)
                .with_scale(channel, Some(h), old, new)
                .inspect(f, &data.timeline, Some(h))
                .link_cursor(cursor, 7, Some(Box::new(depth)), None),
        });
    }
    plots
}

fn pair_scale([read, write]: [&crate::History; 2], style: Settings, decimal: bool) -> (f64, f64) {
    let limit = |prior| {
        let values = [read, write].into_iter().flat_map(|h| {
            if prior {
                h.previous_window(style.columns(), style.regions()).0
            } else {
                style.visible(h)
            }
        });
        if decimal {
            ceiling(values.collect())
        } else {
            // Round byte axes to powers of two so 4 KB requests sit
            // on a familiar scale even when the other direction is idle.
            let peak = values.filter_map(Reading::into_value).fold(1f32, f32::max);
            f64::from(peak).log2().ceil().exp2()
        }
    };
    (limit(true), limit(false))
}

fn request_size(value: Reading<f32>) -> String {
    display(value, |n| crate::format::format_bytes(n.round() as u64))
}

fn packet_size(value: Reading<f32>) -> String {
    display(value, |n| crate::format::whole_bytes(n.round() as u64))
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
    rate_plot(data, f, style, d, cursor, Metric::Rates)
}

fn rate_plot(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    d: &Device,
    cursor: &LinkedCursor,
    metric: Metric,
) -> Option<EventRates> {
    let (keys, labels, rates, plot_id) = match &d.id {
        Id::DiskRead(_) if metric == Metric::Errors => (
            metric.keys(d)?,
            ["Read errors/s", "Write errors/s"],
            None,
            "disk-errors-plot",
        ),
        Id::DiskRead(_) if metric == Metric::Retries => (
            metric.keys(d)?,
            ["Read retries/s", "Write retries/s"],
            None,
            "disk-retries-plot",
        ),
        Id::NetRx(_) if metric == Metric::Errors => (
            metric.keys(d)?,
            ["Receive errors/s", "Send errors/s"],
            None,
            "network-errors-plot",
        ),
        Id::NetRx(_) if metric == Metric::Multicast => (
            metric.keys(d)?,
            ["Multicast in/s", "Multicast out/s"],
            None,
            "network-multicast-plot",
        ),
        Id::NetRx(_) if metric == Metric::Drops => (
            metric.keys(d)?,
            ["Receive drops/s", "Send drops/s"],
            None,
            "network-drops-plot",
        ),
        Id::DiskRead(id) => (
            metric.keys(d)?,
            ["Read IOPS", "Write IOPS"],
            data.latest()
                .and_then(|s| s.disk(id))
                .and_then(|disk| disk.iops),
            "disk-iops-plot",
        ),
        Id::NetRx(id) => (
            metric.keys(d)?,
            ["Packets in/s", "Packets out/s"],
            data.latest()
                .and_then(|s| s.network(id))
                .and_then(|net| net.packets)
                .map(|p| p.per_second),
            "network-packets-plot",
        ),
        _ => return None,
    };
    let history = data.history();
    let pair = [history.get(&keys[0])?, history.get(&keys[1])?];
    let rates = if matches!(
        metric,
        Metric::Errors | Metric::Drops | Metric::Multicast | Metric::Retries
    ) {
        pair.map(|h| h.latest().unwrap_or_default().map(f64::from))
    } else {
        rates.unwrap_or_default()
    };
    let (old, new) = pair_scale(pair, style, true);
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

#[derive(Default, Clone, Copy, Hash, Eq, PartialEq)]
pub(super) enum Metric {
    #[default]
    Rates,
    Size,
    Errors,
    Drops,
    Multicast,
    Retries,
}

impl Metric {
    fn keys(self, d: &Device) -> Option<[Id; 2]> {
        Some(match (self, &d.id) {
            (Self::Rates, Id::DiskRead(id)) => {
                [Id::DiskReadIops(id.clone()), Id::DiskWriteIops(id.clone())]
            }
            (Self::Rates, Id::NetRx(id)) => {
                [Id::NetRxPackets(id.clone()), Id::NetTxPackets(id.clone())]
            }
            (Self::Size, Id::DiskRead(id)) => {
                [Id::DiskReadSize(id.clone()), Id::DiskWriteSize(id.clone())]
            }
            (Self::Size, Id::NetRx(id)) => [Id::NetRxSize(id.clone()), Id::NetTxSize(id.clone())],
            (Self::Errors, Id::DiskRead(id)) => [
                Id::DiskReadErrors(id.clone()),
                Id::DiskWriteErrors(id.clone()),
            ],
            (Self::Retries, Id::DiskRead(id)) => [
                Id::DiskReadRetries(id.clone()),
                Id::DiskWriteRetries(id.clone()),
            ],
            (Self::Errors, Id::NetRx(id)) => {
                [Id::NetRxErrors(id.clone()), Id::NetTxErrors(id.clone())]
            }
            (Self::Multicast, Id::NetRx(id)) => [
                Id::NetRxMulticast(id.clone()),
                Id::NetTxMulticast(id.clone()),
            ],
            (Self::Drops, Id::NetRx(id)) => {
                [Id::NetRxDrops(id.clone()), Id::NetTxDrops(id.clone())]
            }
            _ => return None,
        })
    }

    fn histories<'a>(
        self,
        data: &'a TelemetryState,
        d: &Device,
    ) -> Option<[&'a crate::History; 2]> {
        let [a, b] = self.keys(d)?.each_ref().map(|key| data.history().get(key));
        Some([a?, b?])
    }
}

/// Remember the metric and animation clocks across samples and appearance
/// changes. The owning Performance pane resets both on device navigation.
#[derive(Default)]
pub(super) struct Views {
    pub(super) metric: Rc<Cell<Metric>>,
    tabs: Rc<RefCell<navigation::TabSlide>>,
    shown: Cell<Option<Metric>>,
    fade: navigation::Reveal,
}

impl Views {
    pub(super) fn choices(
        data: &TelemetryState,
        d: &Device,
    ) -> Vec<(Metric, &'static str, &'static str, &'static str)> {
        let (rates, size, tip) = match d.id {
            Id::DiskRead(_) => ("IOPS", "Request size", "Average request size"),
            Id::NetRx(_) => ("Packets/s", "Packet size", "Average packet size"),
            _ => return Vec::new(),
        };
        let (error_tip, error_tab) = if matches!(d.id, Id::DiskRead(_)) {
            ("Disk errors/s", "transfer-disk-errors")
        } else {
            ("Interface errors/s", "transfer-errors")
        };
        let size = if narrow() { "Size" } else { size };
        let mut choices = Vec::new();
        for choice in [
            (Metric::Rates, rates, rates, "transfer-rates"),
            (Metric::Size, size, tip, "transfer-sizes"),
            (Metric::Errors, "Errors", error_tip, error_tab),
            (
                Metric::Retries,
                "Retries",
                "Disk retries/s",
                "transfer-retries",
            ),
            (Metric::Drops, "Drops", "Local drops/s", "transfer-drops"),
            (
                Metric::Multicast,
                "Multicast",
                "Multicast packets/s",
                "transfer-multicast",
            ),
        ] {
            if choice.0.histories(data, d).is_some_and(|pair| {
                choice.0 == Metric::Rates
                    || pair.iter().any(|h| h.values().rev().any(f32::is_finite))
            }) {
                choices.push(choice);
            }
        }
        choices
    }
    pub(super) fn controls(
        &self,
        data: &TelemetryState,
        f: &Fonts,
        style: Settings,
        d: &Device,
    ) -> Option<View> {
        let choices = Self::choices(data, d);
        let active = choices
            .iter()
            .position(|c| c.0 == self.metric.get())
            .unwrap_or(0);
        // A drive can report retries without operation counts. In that
        // case show its measured series directly, without a dead IOPS tab.
        self.metric
            .set(choices.get(active).map_or(Metric::Rates, |c| c.0));
        if choices.len() <= 1 {
            self.shown.set(None);
            return None;
        }
        let mut buttons = agg_gui::FlexRow::new().with_gap(3.);
        let compact_tabs = choices.len() > 4 && narrow();
        for (value, name, tooltip, id) in choices {
            let selection = self.metric.clone();
            let tabs = self.tabs.clone();
            let caption = match (compact_tabs, value) {
                (true, Metric::Rates) => "Pkt/s",
                (true, Metric::Multicast) => "Mcast",
                _ => name,
            };
            let button = agg_gui::Button::new(f.tr(caption), f.ui.clone());
            let button = if compact_tabs {
                button.with_compact()
            } else {
                button
            };
            buttons = buttons.add(Box::new(
                button
                    .with_font_size(12.)
                    .with_ghost()
                    .with_active_fn(|| false)
                    .with_name(id)
                    .with_tooltip(f.tr(tooltip))
                    .on_click(move || {
                        if selection.replace(value) != value {
                            tabs.borrow_mut().changed();
                        }
                        agg_gui::animation::request_draw();
                    }),
            ));
        }
        Some(navigation::tabs(
            buttons,
            active,
            self.tabs.clone(),
            style.motion,
            "transfer-view-marker",
        ))
    }
}

fn sizes(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    d: &Device,
    cursor: &LinkedCursor,
) -> Option<EventRates> {
    let histories = Metric::Size.histories(data, d)?;
    let disk = matches!(d.id, Id::DiskRead(_));
    let (labels, plot_id) = if disk {
        (["Avg read size", "Avg write size"], "disk-size-plot")
    } else {
        (["Avg packet in", "Avg packet out"], "packet-size-plot")
    };
    let (old, new) = pair_scale(histories, style, false);
    let mut graph = TraceGraph::new(d.channel)
        .styled(style)
        .sampled(data.sampled_at)
        .byte_axes(f, old, new);
    for (i, h) in histories.iter().enumerate() {
        graph = graph.with_scale(d.traces[i].1, Some(h), old, new);
    }
    let graph = graph
        .inspect(f, &data.timeline, Some(histories[0]))
        .link_cursor(cursor, 1, None, None);
    let graph = if disk {
        graph.byte_labels(labels.into())
    } else {
        graph.packet_labels(labels)
    };
    let values = histories.map(|h| {
        let value = h.latest().unwrap_or_default();
        if disk {
            request_size(value)
        } else {
            packet_size(value)
        }
    });
    Some(EventRates {
        labels,
        plot_id,
        graph,
        values,
    })
}

fn operations(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    d: &Device,
    cursor: &LinkedCursor,
    views: &Views,
) -> Option<(View, View)> {
    let metric = views.metric.get();
    let show_sizes = metric == Metric::Size;
    let EventRates {
        graph,
        labels,
        values,
        plot_id,
    } = if show_sizes {
        sizes(data, f, style, d, cursor)?
    } else {
        rate_plot(data, f, style, d, cursor, metric)?
    };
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
                            .with_name(if show_sizes {
                                ["transfer-size-first", "transfer-size-second"][i].to_owned()
                            } else {
                                format!("stat-{name}")
                            }),
                    )),
            ),
            1.,
        );
    }
    let plot = graph.with_name(plot_id);
    let changed = views
        .shown
        .replace(Some(metric))
        .is_some_and(|old| old != metric);
    Some((
        Box::new(legend),
        views.fade.wrap_at(
            changed,
            style.motion,
            Box::new(plot),
            views.tabs.borrow_mut().plot_start(),
        ),
    ))
}
