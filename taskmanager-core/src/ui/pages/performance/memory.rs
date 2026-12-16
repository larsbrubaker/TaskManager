//! Static hardware facts beside live memory usage. The marks indicate a
//! count, not the physical order or serviceability of individual modules.
use super::*;
use crate::{settings::Settings, telemetry::MemoryInfo};

pub(super) fn header(d: &Device, f: &Fonts, memory: &MemoryInfo, style: Settings) -> View {
    let usage = device_subtitle(f, d);
    use agg_gui::{widgets::FlowLeftRightWithWrapping, Insets, Size};
    let mut flow = FlowLeftRightWithWrapping::new();
    flow.row_margin = Insets::ZERO;
    flow.row_padding = Insets::symmetric(0., 1.);
    let width = if memory.occupancy().is_some() || memory.speed_mts.is_value() {
        214.
    } else {
        130.
    };
    flow.add_child(Box::new(
        label(f, usage, 15.)
            .with_min_size(Size::new(width, 0.))
            .with_h_anchor(HAnchor::STRETCH)
            .with_color(if style.colored {
                ink(d.channel)
            } else {
                current_visuals().text_color
            })
            .with_name("memory-usage")
            .with_ellipsis_if_clipped(true)
            .with_tooltip(usage),
    ));
    let info = hardware(row(), f, memory, style);
    if !info.children().is_empty() {
        flow.add_child(Box::new(info.with_min_size(Size::new(width, 0.))));
    }
    flow.add_child(header::window(f, d, style, "performance-window"));
    Box::new(flow)
}

/// The scroll view offers unbounded height. Reserve space for the wrapped
/// header and two rows of readings even on a 600-point display. Above 700,
/// share extra height between the usage history and the lower charts.
pub(super) fn plot_height(data: &TelemetryState, activity_rows: usize) -> f64 {
    let height = agg_gui::widget::current_viewport().height.round();
    let base = match activity_rows {
        0 if Comparison::ALL.into_iter().any(|kind| kind.available(data)) => 204.,
        0 => 262.,
        1 => 170.,
        _ => 128.,
    };
    let extra = ((height - 700.) * 0.75).max(0.).round();
    (base + extra).min(360.).min((height - 400.).max(128.))
}

pub(super) const SUMMARY: [&str; 4] = ["In use", "Available", "Cached", "Swap used"];

/// Keep the primary readings next to the history they describe. Fixed widths
/// prevent changes in precision or units from moving the activity graphs.
pub(super) fn summary(d: &Device, f: &Fonts, style: Settings) -> Option<View> {
    let v = current_visuals();
    let mut strip = agg_gui::widgets::WeightedWrapRow::new(122., 40., 6.);
    for key in SUMMARY {
        let Some((_, value)) = d.stats.iter().find(|(name, _)| *name == key) else {
            continue;
        };
        let caption = f.tr(key);
        let value = f.tr(value);
        let tint = if key == "In use" && style.colored {
            ink(d.channel)
        } else {
            v.text_color
        };
        let cell = column()
            .with_gap(1.)
            .add(line(f, caption, 11.5, crate::theme::caption_color(&v)))
            .add(Box::new(
                readout(f, style, value, 15.)
                    .with_name(format!("stat-{key}"))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_color(tint)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(format!("{caption}  {value}")),
            ));
        strip.push(Box::new(cell), 1.);
    }
    if strip.children().is_empty() {
        None
    } else {
        Some(Box::new(strip))
    }
}

fn hardware(mut line: FlexRow, f: &Fonts, memory: &MemoryInfo, style: Settings) -> FlexRow {
    let v = current_visuals();
    let speed = memory
        .speed_mts
        .into_value()
        .filter(|&n| n > 0)
        .map(|n| format!("{n} MT/s"));
    let specs = [memory.kind.value().map(String::as_str), speed.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ");
    if !specs.is_empty() {
        line = line.add_flex(
            Box::new(
                readout(f, style, &specs, 13.)
                    .with_name("memory-hardware")
                    .with_align(LabelAlign::Right)
                    .with_color(v.text_color)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(specs),
            ),
            1.,
        );
    }
    let Some((used, total)) = memory.occupancy() else {
        return line;
    };
    let tint = if style.colored {
        ink(Channel::Memory)
    } else {
        v.text_color
    };
    let caption = format!("{used} / {total}");
    let hint = format!("{}  {caption}", f.tr("Slots used"));
    if total <= 8 {
        let mut marks = FlexRow::new().with_gap(3.).with_v_anchor(VAnchor::CENTER);
        for i in 0..total {
            let color = if i < used {
                tint
            } else {
                v.text_color.with_alpha(0.17)
            };
            marks = marks.add(Box::new(
                SizedBox::new()
                    .with_width(5.)
                    .with_height(14.)
                    .with_child(Box::new(
                        Container::new()
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_v_anchor(VAnchor::STRETCH)
                            .with_corner_radius(1.5)
                            .with_background(color),
                    )),
            ));
        }
        line = line.add(Box::new(
            SizedBox::new()
                .with_width(f64::from(total) * 8. - 3.)
                .with_height(14.)
                .with_v_anchor(VAnchor::CENTER)
                .with_child(Box::new(marks)),
        ));
    }
    line.add(Box::new(
        readout(f, style, caption, 13.)
            .with_color(tint)
            .with_tooltip(hint)
            .with_name("memory-slots"),
    ))
}

pub(in crate::ui::pages) struct MemoryPlot {
    pub graph: TraceGraph,
    pub third: Option<ExtraTrace>,
    pub values: [(Channel, &'static str, String); 2],
}

pub(in crate::ui::pages) struct ExtraTrace {
    pub value: (Channel, &'static str, String),
    pub id: &'static str,
    hint: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui::pages) enum Comparison {
    Compressor,
    Commit,
    Backing,
    Lists,
    Cache,
    Free,
    Composition,
    Tagged,
    ListBacking,
}

impl Comparison {
    pub(in crate::ui::pages) const ALL: [Self; 9] = [
        Self::Compressor,
        Self::Commit,
        Self::Backing,
        Self::Lists,
        Self::ListBacking,
        Self::Cache,
        Self::Free,
        Self::Composition,
        Self::Tagged,
    ];

    fn series(self) -> [Id; 2] {
        match self {
            Self::Tagged => [Id::TaggedResident, Id::TaggedCompressed],
            Self::Compressor => [Id::CompressorOriginal, Id::CompressorResident],
            Self::Composition => [Id::AppBytes, Id::WiredBytes],
            Self::Free => [Id::FreeBytes, Id::SpeculativeBytes],
            Self::Cache => [Id::CachedBytes, Id::PurgeableBytes],
            Self::Lists => [Id::ActiveBytes, Id::InactiveBytes],
            Self::ListBacking => [Id::ListAnonymous, Id::ListFileBacked],
            Self::Backing => [Id::Anonymous, Id::FileBacked],
            Self::Commit => [Id::Committed, Id::CommitLimit],
        }
    }

    pub(in crate::ui::pages) fn available(self, data: &TelemetryState) -> bool {
        self.series().iter().all(|id| {
            data.history()
                .get(id)
                .is_some_and(|h| h.values().next_back().is_some())
        })
    }

    pub(in crate::ui::pages) fn key(self) -> &'static str {
        match self {
            Self::Tagged => "tagged",
            Self::Compressor => "compressor",
            Self::Backing => "backing",
            Self::Composition => "composition",
            Self::Free => "free-pages",
            Self::Cache => "cache",
            Self::Lists => "page-lists",
            Self::ListBacking => "list-backing",
            Self::Commit => "commit",
        }
    }

    pub(in crate::ui::pages) fn title(self) -> &'static str {
        match self {
            Self::Tagged => "Tagged pages",
            Self::Compressor => "Compressor",
            Self::Backing => "Page backing",
            Self::Composition => "Memory composition",
            Self::Free => "Free pages",
            Self::Cache => "Memory cache",
            Self::Lists => "Page lists",
            Self::ListBacking => "Active and inactive by type",
            Self::Commit => "Commit charge",
        }
    }

    pub(in crate::ui::pages) fn plot(
        self,
        data: &TelemetryState,
        fonts: &Fonts,
        style: Settings,
    ) -> Option<MemoryPlot> {
        use crate::format::format_bytes;
        if !self.available(data) {
            return None;
        }
        let ram = &data.latest()?.memory;
        let [Some(first), Some(second)] = self.series().each_ref().map(|id| data.history().get(id))
        else {
            return None;
        };
        // A third measurement can arrive late or be absent from a recording.
        // Use the same scale for every visible series, including historical peaks.
        let extra = match self {
            Self::Commit => Some((
                Id::CommitPeak,
                "Peak commit",
                ram.commit_peak.unwrap_or_default(),
                "commit-peak",
                "Highest commit charge since system startup",
            )),
            Self::Composition => Some((
                Id::CompressorResident,
                "Compressed",
                ram.compressed,
                "composition-compressed",
                "RAM occupied by compressed data",
            )),
            _ => None,
        }
        .and_then(|(id, name, value, key, hint)| {
            let h = data.history().get(&id)?;
            h.values().next_back()?;
            Some((h, name, value, key, hint))
        });
        let histories = [first, second];
        let ceiling = |prior: bool| {
            let peak = histories
                .into_iter()
                .chain(extra.map(|(history, ..)| history))
                .flat_map(|h| {
                    if prior {
                        h.previous_window(style.columns(), style.regions()).0
                    } else {
                        style.visible(h)
                    }
                })
                .filter_map(Reading::into_value)
                .fold(0f32, f32::max);
            // Round up to a stable binary scale. Include every trace since
            // committed memory can exceed the reported limit.
            let step = (1u64 << 20) as f64;
            (f64::from(peak) / step).max(1.).log2().ceil().exp2() * step
        };
        let (old, new) = (ceiling(true), ceiling(false));
        let mut graph = TraceGraph::new(Channel::Memory)
            .styled(style)
            .sampled(data.sampled_at)
            .byte_axes(fonts, old, new);
        let (names, readings) = match self {
            Self::Compressor => (
                ["Original size", "Compressed"],
                [ram.compressor_original.unwrap_or_default(), ram.compressed],
            ),
            Self::Composition => (["App memory", "Wired"], [ram.app, ram.wired]),
            Self::Free => {
                let pool = ram.free_pages.unwrap_or_default();
                (["Free", "Speculative"], [pool.free, pool.speculative])
            }
            Self::Cache => (
                ["Cached", "Purgeable"],
                [ram.cached, ram.purgeable.unwrap_or_default()],
            ),
            Self::Lists => {
                let lists = ram.page_lists.unwrap_or_default();
                (["Active", "Inactive"], [lists.active, lists.inactive])
            }
            Self::Tagged => {
                let tagged = ram.tagged_pages.unwrap_or_default();
                (
                    ["Resident", "Compressed"],
                    [tagged.resident, tagged.compressed],
                )
            }
            Self::Backing | Self::ListBacking => {
                let backing = if self == Self::ListBacking {
                    ram.list_backing
                } else {
                    ram.backing
                }
                .unwrap_or_default();
                (
                    ["Anonymous", "File-backed"],
                    [backing.anonymous, backing.file_backed],
                )
            }
            Self::Commit => (
                ["Committed", "Commit limit"],
                [ram.committed, ram.commit_limit.unwrap_or_default()],
            ),
        };
        let values = [0, 1].map(|i| {
            (
                [Channel::Memory, Channel::Disk][i],
                names[i],
                display(readings[i], format_bytes),
            )
        });
        for ((channel, ..), history) in values.iter().zip(histories) {
            graph = graph.with_scale(*channel, Some(history), old, new);
        }
        let mut names = names.to_vec();
        let third = if let Some((history, name, reading, id, hint)) = extra {
            let channel = Channel::Energy;
            graph = graph.with_scale(channel, Some(history), old, new);
            names.push(name);
            Some(ExtraTrace {
                value: (channel, name, display(reading, format_bytes)),
                id,
                hint,
            })
        } else {
            None
        };
        let graph = graph
            .inspect(fonts, &data.timeline, Some(first))
            .byte_labels(names);
        Some(MemoryPlot {
            graph,
            values,
            third,
        })
    }

    pub(super) fn chart(
        self,
        data: &TelemetryState,
        fonts: &Fonts,
        style: Settings,
        cursor: &LinkedCursor,
    ) -> Option<View> {
        let MemoryPlot {
            graph,
            values,
            third,
        } = self.plot(data, fonts, style)?;
        // Usage, one slot per activity and pressure precede the comparisons.
        let panel = paging::COUNT + 2 + self as usize;
        let (name, labels) = match self {
            Self::Compressor => (
                "compressor-size-plot",
                [
                    (
                        "compressor-original",
                        "Size of pages before compression, including any swapped out",
                    ),
                    ("compressor-resident", "RAM occupied by compressed data"),
                ],
            ),
            Self::Composition => (
                "composition-plot",
                [
                    (
                        "composition-app",
                        "Anonymous memory excluding purgeable pages",
                    ),
                    ("composition-wired", "RAM that must stay resident"),
                ],
            ),
            Self::Free => (
                "free-pages-plot",
                [
                    ("pages-free", "Unused RAM, excluding speculative pages"),
                    ("pages-speculative", "Reclaimable data read ahead from disk"),
                ],
            ),
            Self::Cache => (
                "cache-plot",
                [
                    ("cache-total", "File-backed and purgeable memory combined"),
                    (
                        "cache-purgeable",
                        "Part of the cache that apps allow the system to discard",
                    ),
                ],
            ),
            Self::Lists => (
                "page-lists-plot",
                [
                    ("pages-active", "RAM on the active list, recently accessed"),
                    ("pages-inactive", "RAM on the inactive list, still resident"),
                ],
            ),
            Self::Tagged => (
                "tagged-plot",
                [
                    ("tagged-resident", "Tagged pages currently in RAM"),
                    (
                        "tagged-compressed",
                        "Original size of tagged pages in the compressor",
                    ),
                ],
            ),
            Self::ListBacking => (
                "list-backing-plot",
                [
                    (
                        "list-anonymous",
                        "Anonymous pages on the active and inactive lists",
                    ),
                    (
                        "list-file",
                        "File-backed pages on the active and inactive lists",
                    ),
                ],
            ),
            Self::Backing => (
                "backing-plot",
                [
                    (
                        "backing-anonymous",
                        "Anonymous pages in RAM, including purgeable memory",
                    ),
                    ("backing-file", "Pages in RAM backed by files"),
                ],
            ),
            Self::Commit => (
                "commit-plot",
                [
                    ("commit-used", "Virtual memory committed by the system"),
                    (
                        "commit-limit",
                        "Current system limit, which may change or be exceeded",
                    ),
                ],
            ),
        };
        // Keep three keys on one line at the default desktop size. Allow
        // more room for translated labels and fixed-width instrument text.
        let minimum = if third.is_some()
            && style.language == crate::language::Language::English
            && style.display_font == crate::settings::DisplayFont::NotoSans
        {
            184.
        } else {
            205.
        };
        let mut legend = agg_gui::widgets::WeightedWrapRow::new(minimum, 21., 5.);
        let labels = labels
            .into_iter()
            .chain(third.as_ref().map(|t| (t.id, t.hint)));
        for (i, ((channel, name, reading), (id, hint))) in values
            .into_iter()
            .chain(third.map(|t| t.value))
            .zip(labels)
            .enumerate()
        {
            let color = if style.colored {
                ink(channel)
            } else {
                current_visuals().text_color
            };
            let text = format!("{}  {}", fonts.tr(name), fonts.tr(&reading));
            let item = row()
                .with_gap(6.)
                .with_v_anchor(VAnchor::STRETCH)
                .add(trace_key(color, if style.dashed_overlay() { i } else { 0 }))
                .add_flex(
                    Box::new(
                        readout(fonts, style, &text, 13.)
                            .with_name(id)
                            .with_color(color)
                            .with_h_anchor(HAnchor::STRETCH)
                            .with_ellipsis_if_clipped(true)
                            .with_tooltip(format!("{text} · {}", fonts.tr(hint))),
                    ),
                    1.,
                );
            legend.push(Box::new(item), 1.);
        }
        let graph = graph.link_cursor(cursor, panel, None, None).with_name(name);
        Some(Box::new(
            FlexColumn::new()
                .with_h_anchor(HAnchor::STRETCH)
                .with_gap(4.)
                .add(Box::new(
                    label(fonts, fonts.tr(self.title()), 13.).with_bold(true),
                ))
                .add(Box::new(legend))
                .add(fixed(104., Box::new(graph))),
        ))
    }
}
