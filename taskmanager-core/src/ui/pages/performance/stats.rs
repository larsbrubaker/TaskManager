//! Lay out device readings and keep related CPU policies together.
use super::*;

pub(super) const COLUMNS: usize = 4;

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
    // Keep hardware facts above the read/write pairs. Adding a block
    // size should never strand the average write size on its own line.
    let facts = if matches!(counters.first(), Some(("Capacity", _))) {
        counters
            .iter()
            .position(|(key, _)| *key == "Total read")
            .unwrap_or(counters.len())
    } else {
        0
    };
    let (facts, counters) = counters.split_at(facts);
    facts
        .chunks(5)
        .chain(counters.chunks(columns))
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
    } else {
        COLUMNS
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
            "Block size" => Some(format!(
                "{} · {}",
                value,
                fonts.tr("Size of one logical block on this drive")
            )),
            "MTU" => Some(format!(
                "{} · {}",
                value,
                fonts.tr("Maximum transmission unit configured for this interface")
            )),
            "Avg packet in" | "Avg packet out" => Some(format!(
                "{} · {}",
                fonts.tr(value),
                fonts.tr("Average bytes per packet during this sample")
            )),
            "Multicast in" | "Multicast out" => Some(format!(
                "{} · {}",
                fonts.tr(value),
                fonts.tr("Multicast packets since the interface counters reset")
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
        when_visible(Box::new(panel))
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
                    .with_child(make_cell(name, value, 15., false)),
            ));
        }
        return Box::new(body.add(Box::new(memory)));
    }
    for (stats, has_policy) in rows(stats, columns).map(|s| (s, false)).chain(policy_row) {
        let drive_facts = stats.len() == 5 && stats[0].0 == "Capacity";
        let minimum = if matches!(stats.first(), Some(("Read requests", _))) {
            220.
        } else if split.is_some() || drive_facts {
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
                make_cell(name, value, size, has_policy && i >= extra.len()),
                match *name {
                    "NUMA nodes" if has_policy && stats.len() == 4 => 0.64,
                    "Block size" => 1.16,
                    "System disk" => 1.14,
                    "Type" if drive_facts && matches!(value.as_str(), "SSD" | "HDD") => 0.70,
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
