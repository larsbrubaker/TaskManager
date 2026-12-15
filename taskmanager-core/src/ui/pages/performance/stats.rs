//! Lay out device readings and keep related CPU policies together.
use super::*;
use agg_gui::{DrawCtx, Event, EventResult, Rect, Size};

// These cards contain only static labels and a background. Keep them laid
// out for scrolling, but defer text rasterization until a card is visible.
// Live GPU allocation meters have their own paint clock and stay outside.
struct StatCard {
    bounds: Rect,
    children: Vec<View>,
}

impl Widget for StatCard {
    fn type_name(&self) -> &'static str {
        "StatCard"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::STRETCH
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn layout(&mut self, size: Size) -> Size {
        let measured = self.children[0].layout(size);
        self.children[0].set_bounds(Rect::new(0., 0., measured.width, measured.height));
        measured
    }
    fn skip_paint_when_clipped_out(&self) -> bool {
        true
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// Give long addresses and cumulative request counts their own rows.
/// Chart sizing and layout must agree on the number of rows.
pub(super) fn rows<'a>(
    stats: &'a [(&'static str, String)],
    columns: usize,
) -> impl Iterator<Item = &'a [(&'static str, String)]> {
    let boundary = stats
        .iter()
        .position(|(name, _)| matches!(*name, "Hardware address" | "Read requests"))
        .unwrap_or(stats.len());
    let (counters, tail) = stats.split_at(boundary);
    let requests = if matches!(tail.first(), Some(("Read requests", _))) {
        2.min(tail.len())
    } else {
        0
    };
    let (requests, rest) = tail.split_at(requests);
    counters
        .chunks(columns)
        .chain(requests.chunks(2))
        .chain(rest.chunks(columns))
}

pub(super) fn grid(
    mut body: FlexColumn,
    state: &AppState,
    data: &TelemetryState,
    fonts: &Fonts,
    d: &Device,
    stats: &[(&'static str, String)],
) -> View {
    let v = current_visuals();
    let columns = if matches!(&d.id, Id::GpuUtil(_) | Id::NpuActive(_)) {
        d.stats.len().clamp(1, 5)
    } else if matches!(d.id, Id::DiskRead(_) | Id::NetRx(_)) {
        transfer::columns(d)
    } else {
        4
    };
    let split = match &d.id {
        Id::GpuUtil(id) => data
            .latest()
            .and_then(|s| s.gpu(id))
            .filter(|g| g.shared_used.is_some()),
        _ => None,
    };
    let mut policy = if d.id == Id::CpuTotal {
        cpu::policy(&data.machine().cpu)
    } else {
        Vec::new()
    };
    // Complete the final CPU row when the policy fields fit together.
    // Otherwise keep them on their own line so long driver names have room.
    let tail = stats.len() % columns;
    let merge = !policy.is_empty() && tail > 0 && tail + policy.len() <= columns;
    let (stats, extra) = stats.split_at(if merge {
        stats.len() - tail
    } else {
        stats.len()
    });
    policy.splice(..0, extra.iter().cloned());
    let policy_row = (!policy.is_empty()).then_some((policy.as_slice(), true));
    let make_cell = |name: &str, value: &str, size: f64, is_policy: bool| {
        let short = match (name, value) {
            ("Virtualization", CpuInfo::APPLE_HV_SUPPORTED) => "Supported",
            ("Virtualization", CpuInfo::APPLE_HV_UNSUPPORTED) => "Unsupported",
            ("Virtualization", CpuInfo::FIRMWARE_VIRTUALIZATION) => "Enabled",
            _ => value,
        };
        let detail = match name {
            "Read requests" | "Write requests" => Some(format!(
                "{} · {}",
                fonts.tr(value),
                fonts.tr("Completed requests since the disk counters reset")
            )),
            "Receive drops" | "Send drops" => Some(format!(
                "{} · {}",
                fonts.tr(value),
                fonts.tr("Packets discarded at this interface since its counters reset")
            )),
            _ => cpu::cache_detail(&data.machine().cpu, name, fonts),
        };
        let pair = column()
            .with_padding(9.)
            .with_gap(4.)
            .add(line(
                fonts,
                fonts.tr(name),
                11.5,
                crate::theme::caption_color(&v),
            ))
            .add(Box::new(
                readout(
                    fonts,
                    state.settings(),
                    if is_policy { short } else { fonts.tr(short) },
                    size,
                )
                .with_name(format!("stat-{name}"))
                .with_color(v.text_color)
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_tooltip(detail.as_deref().unwrap_or_else(|| {
                    if is_policy {
                        value
                    } else {
                        fonts.tr(value)
                    }
                })),
            ));
        let panel = Container::new()
            .with_background(v.window_fill)
            .with_corner_radius(7.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .add(Box::new(pair));
        StatCard {
            bounds: Rect::default(),
            children: vec![Box::new(panel)],
        }
    };
    if d.id == Id::MemoryUsed {
        // Memory cards share a wrapping row so usage, totals and hardware
        // readings remain legible when the device list leaves a narrow pane.
        let mut memory = agg_gui::widgets::FlowLeftRightWithWrapping::new();
        memory.row_margin = agg_gui::Insets::ZERO;
        memory.row_padding = agg_gui::Insets::ZERO;
        for (name, value) in stats {
            if memory::SUMMARY.contains(name) {
                continue;
            }
            memory.add_child(Box::new(
                SizedBox::new()
                    .with_min_size(agg_gui::Size::new(121., 63.))
                    .with_margin(agg_gui::Insets::all(3.5))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_height(63.)
                    .with_child(Box::new(make_cell(name, value, 15., false))),
            ));
        }
        return Box::new(body.add(Box::new(memory)));
    }
    for (stats, has_policy) in rows(stats, columns).map(|s| (s, false)).chain(policy_row) {
        let minimum = if matches!(stats.first(), Some(("Read requests", _))) {
            220.
        } else if split.is_some() {
            104.
        } else {
            121.
        };
        let mut group = agg_gui::widgets::WeightedWrapRow::new(minimum, 63., 7.);
        for (i, (name, value)) in stats.iter().enumerate() {
            if let Some(gpu) = split {
                if let Some(card) = gpu::allocation_card(data, gpu, name, fonts, state.settings()) {
                    group.push(card, 1.6);
                    continue;
                }
            }
            let size = if has_policy { 12.5 } else { 15. };
            group.push(
                Box::new(make_cell(name, value, size, has_policy && i >= extra.len())),
                match *name {
                    "NUMA nodes" if has_policy && stats.len() == 4 => 0.64,
                    "Hardware address" => 1.35,
                    "IPv6" => 1.9,
                    _ => 1.,
                },
            );
        }
        body = body.add(Box::new(group));
    }
    Box::new(body)
}
