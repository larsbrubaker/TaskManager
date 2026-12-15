//! A static Neural Engine can supply hardware facts without a live chart.
use super::*;
use crate::telemetry::NpuInfo;

pub(in crate::ui::pages) fn has_neural_history(data: &TelemetryState, n: &NpuInfo) -> bool {
    // Older providers and recordings may omit the first activity sample.
    !n.cores.is_value()
        || data.latest().is_some_and(|s| s.npu(&n.id).is_some())
        || data.history().get(&Id::NpuActive(n.id.clone())).is_some()
}

pub(super) fn append(list: &mut Vec<Device>, data: &TelemetryState, s: &Snapshot, style: Settings) {
    let m = data.machine();
    for (i, n) in m.npus.iter().enumerate() {
        let mut d = Device::new(
            Id::NpuActive(n.id.clone()),
            Channel::Npu,
            &format!("NPU {i}"),
            n.name.clone(),
            s.npu(&n.id).map(|n| n.active_pct).unwrap_or_default(),
        );
        d.traces[0].2 = "Active residency";
        if !has_neural_history(data, n) {
            d.inventory_cores = n.cores.value().copied();
            d.traces.clear();
        }
        if !n.blocks.is_unsupported() {
            d.stat("Hardware blocks", count(n.blocks));
        }
        if n.cores.is_value() && d.inventory_cores.is_none() {
            d.stat("NPU cores", count(n.cores));
        }
        if let Some([_, avg, peak]) = data
            .history()
            .get(&d.id)
            .and_then(|h| h.window_stats(style.columns(), style.regions()))
        {
            d.stat("Average", format!("{avg:.1}%"));
            d.stat("Peak", format!("{peak:.1}%"));
        }
        list.push(d);
    }
}
