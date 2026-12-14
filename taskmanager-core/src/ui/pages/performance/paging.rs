//! Paired page counts share an adaptive axis within each activity graph.
use super::*;
use crate::settings::Settings;

pub(in crate::ui::pages) const COUNT: usize = 6;
pub(in crate::ui::pages) struct Activity {
    pub title: &'static str,
    pub key: &'static str,
    pub labels: [&'static str; 2],
    pub channels: [Channel; 2],
    widgets: [&'static str; 2],
    ids: [Id; 2],
}

pub(in crate::ui::pages) fn activities(data: &TelemetryState) -> [Activity; COUNT] {
    let major = data.history().get(&Id::MajorFaults).is_some();
    let subset = if major { "Major" } else { "COW" };
    [
        Activity {
            title: "Swap",
            ids: [Id::SwapIn, Id::SwapOut],
            labels: ["In", "Out"],
            widgets: ["Swap in", "Swap out"],
            channels: [Channel::Network, Channel::Thermals],
            key: "swap-plot",
        },
        Activity {
            title: "Compression",
            ids: [Id::Compress, Id::Decompress],
            labels: ["Compress", "Expand"],
            widgets: ["Compress", "Expand"],
            channels: [Channel::Memory, Channel::Disk],
            key: "compressor-plot",
        },
        Activity {
            title: "Page I/O",
            ids: [Id::PageIn, Id::PageOut],
            labels: ["In", "Out"],
            widgets: ["Page ins", "Page outs"],
            channels: [Channel::Disk, Channel::Energy],
            key: "page-io-plot",
        },
        Activity {
            title: "Page faults",
            ids: [
                Id::Faults,
                if major {
                    Id::MajorFaults
                } else {
                    Id::CopyOnWrite
                },
            ],
            labels: ["Total", subset],
            widgets: ["Faults", subset],
            channels: [Channel::Cpu, Channel::Npu],
            key: "fault-plot",
        },
        Activity {
            title: "Page reuse",
            ids: [Id::Reactivated, Id::Purged],
            labels: ["Reactivated", "Purged"],
            widgets: ["Reactivated", "Purged"],
            channels: [Channel::Network, Channel::Thermals],
            key: "reuse-plot",
        },
        Activity {
            title: "Page creation",
            ids: [Id::ZeroFilled, Id::CopyOnWrite],
            labels: ["Zero fill", "COW"],
            widgets: ["Zero fill", "Creation COW"],
            channels: [Channel::Memory, Channel::Npu],
            key: "creation-plot",
        },
    ]
}

pub(in crate::ui::pages) struct Plot {
    pub graph: TraceGraph,
    pub units: &'static str,
    pub description: &'static str,
    pub hints: [&'static str; 2],
    pub values: [String; 2],
}
impl Activity {
    pub(in crate::ui::pages) fn available(&self, data: &TelemetryState) -> bool {
        let histories = self.ids.each_ref().map(|id| data.history().get(id));
        histories.iter().all(Option::is_some)
            && histories
                .into_iter()
                .flatten()
                .any(|h| h.values().next_back().is_some())
    }

    pub(in crate::ui::pages) fn plot(
        &self,
        data: &TelemetryState,
        f: &Fonts,
        style: Settings,
    ) -> Option<Plot> {
        let ids = &self.ids;
        let major = ids[1] == Id::MajorFaults;
        let faults = ids[0] == Id::Faults;
        let creation = ids[0] == Id::ZeroFilled;
        let units = if creation {
            "Events/sample"
        } else if faults {
            "Faults/sample"
        } else {
            "Pages/sample"
        };
        let description = if creation {
            "Zero-filled pages and copy-on-write faults since the previous sample"
        } else if faults {
            "Page faults since the previous sample"
        } else {
            "Pages since the previous sample"
        };
        let counts = data
            .latest()
            .map(|sample| {
                let memory = &sample.memory;
                if creation {
                    // Reuse the fault history once, keeping both legends at integer precision.
                    let cow = match memory.page_faults {
                        Some(crate::telemetry::PageFaults::CopyOnWrite([_, count])) => count,
                        _ => Reading::Unavailable,
                    };
                    return [memory.zero_filled.unwrap_or(Reading::Unavailable), cow];
                }
                memory
                    .page_counts()
                    .find(|(key, _)| key == ids)
                    .map(|(_, counts)| counts)
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        let [Some(a), Some(b)] = ids.each_ref().map(|id| data.history().get(id)) else {
            return None;
        };
        let history = [a, b];
        let limit = |prior| {
            let values = history
                .into_iter()
                .flat_map(|h| {
                    if prior {
                        h.previous_window(style.columns(), style.regions()).0
                    } else {
                        style.visible(h)
                    }
                })
                .collect();
            // The count axis labels its midpoint with a whole page.
            (transfer::ceiling(values) / 2.).ceil().max(1.) * 2.
        };
        let (old, new) = (limit(true), limit(false));
        let mut graph = TraceGraph::new(self.channels[0])
            .styled(style)
            .sampled(data.sampled_at)
            .count_axes(f, old, new);

        for (i, ch) in self.channels.into_iter().enumerate() {
            graph = graph.with_scale(ch, Some(history[i]), old, new);
        }
        let hints = [0, 1].map(|i| match (faults, i, major) {
            (_, 0, _) if creation => "Pages filled with zeros since the previous sample",
            (_, 1, _) if creation => "Copy-on-write faults since the previous sample",
            (true, 1, true) => "Major faults since the previous sample",
            (true, 1, false) => "Copy-on-write faults since the previous sample",
            (_, 0, _) if ids[0] == Id::Reactivated => {
                "Inactive pages returned to active use since the previous sample"
            }
            (_, 1, _) if ids[0] == Id::Reactivated => {
                "Purgeable pages discarded since the previous sample"
            }
            _ => description,
        });
        Some(Plot {
            graph: graph
                .inspect(f, &data.timeline, Some(a))
                .count_labels(self.labels)
                .latest_counts(counts),
            units,
            description,
            hints,
            values: counts.map(|count| display(count, crate::format::format_count)),
        })
    }
}

pub(super) fn charts(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    cursor: &LinkedCursor,
) -> Option<(View, usize)> {
    let v = current_visuals();
    let mut panels = Vec::new();
    for (index, activity) in activities(data).into_iter().enumerate() {
        let Some(Plot {
            graph,
            units,
            description,
            hints,
            values,
        }) = activity.plot(data, f, style)
        else {
            continue;
        };
        let Activity {
            title,
            labels,
            widgets,
            channels,
            key: plot,
            ..
        } = activity;
        let mut legend = row().with_gap(5.);
        for i in 0..2 {
            let ch = channels[i];

            let text = &values[i];
            let value = format!("{}  {}", f.tr(labels[i]), f.tr(text));
            let color = if style.colored { ink(ch) } else { v.text_color };
            let hint = hints[i];
            legend = legend
                .add(line_key(color, i == 1 && style.dashed_overlay()))
                .add_flex(
                    Box::new(
                        readout(f, style, &value, 12.)
                            .with_name(format!("stat-{}", widgets[i]))
                            .with_color(color)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(format!("{value} · {}", f.tr(hint))),
                    ),
                    1.,
                );
        }
        let panel = column()
            .with_gap(3.)
            .add(Box::new(
                row()
                    .add(Box::new(label(f, f.tr(title), 13.).with_bold(true)))
                    .add_flex(
                        Box::new(
                            label(f, f.tr(units), 11.)
                                .with_color(v.text_dim.lerp(v.text_color, 0.36))
                                .with_h_anchor(HAnchor::STRETCH)
                                .with_align(LabelAlign::Right)
                                .with_ellipsis_if_clipped(true)
                                .with_tooltip(f.tr(description)),
                        ),
                        1.,
                    ),
            ))
            .add(Box::new(legend))
            .add_flex(
                Box::new(
                    graph
                        .link_cursor(cursor, index + 1, None, None)
                        .with_name(plot),
                ),
                1.,
            );
        panels.push(panel);
    }
    if panels.is_empty() {
        return None;
    }
    // Preserve enough width for the hover readout and count scale.
    let rows = panels.len().div_ceil(2);
    let mut grid = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_gap(10.);
    let mut panels = panels.into_iter();
    while let Some(left) = panels.next() {
        let mut charts = agg_gui::widgets::WeightedWrapRow::new(254., 123., 14.);
        charts.push(Box::new(left), 1.);
        if let Some(right) = panels.next() {
            charts.push(Box::new(right), 1.);
        }
        grid = grid.add(Box::new(charts));
    }
    Some((Box::new(grid), rows))
}
