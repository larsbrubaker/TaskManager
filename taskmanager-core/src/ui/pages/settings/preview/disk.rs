//! Each drive keeps its throughput view even if timing counters disappear.
use super::*;

#[derive(Default, PartialEq)]
pub(super) struct Sources {
    pub entries: picker::Entries,
    measured: Vec<SeriesId>,
    pub single: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ViewKind {
    Retries,
    Errors,
    Drops,
    Multicast,
    Timing,
    Latency,
    Size,
}

pub(super) fn view(key: Option<&str>) -> Option<ViewKind> {
    match key?.split_once(':')?.0 {
        "retries" => Some(ViewKind::Retries),
        "errors" => Some(ViewKind::Errors),
        "multicast" => Some(ViewKind::Multicast),
        "drops" => Some(ViewKind::Drops),
        "timing" => Some(ViewKind::Timing),
        "size" => Some(ViewKind::Size),
        "latency" => Some(ViewKind::Latency),
        _ => None,
    }
}

fn observed(data: &TelemetryState) -> impl Iterator<Item = &SeriesId> {
    data.history().ids().filter(|key| {
        matches!(
            key,
            SeriesId::DiskActive(_)
                | SeriesId::DiskResponse(_)
                | SeriesId::DiskInFlight(_)
                | SeriesId::DiskQueueDepth(_)
                | SeriesId::DiskReadErrors(_)
                | SeriesId::DiskWriteErrors(_)
                | SeriesId::DiskReadRetries(_)
                | SeriesId::DiskWriteRetries(_)
                | SeriesId::DiskReadSize(_)
                | SeriesId::DiskWriteSize(_)
                | SeriesId::DiskReadLatency(_)
                | SeriesId::DiskWriteLatency(_)
        ) && data
            .history()
            .get(key)
            .is_some_and(|h| h.values().rev().any(f32::is_finite))
    })
}

impl Sources {
    pub fn matches(&self, data: &TelemetryState) -> bool {
        self.measured.iter().eq(observed(data))
    }
    pub fn new(data: &TelemetryState) -> Self {
        let mut drives = data.machine().disks.iter().collect::<Vec<_>>();
        drives.sort_by_key(|d| !d.is_system);
        let measured = observed(data).cloned().collect::<Vec<_>>();
        let mut entries = Vec::new();
        for d in &drives {
            entries.push((format!("overview:{}", d.id), d.name.clone()));
            if measured.iter().any(|series| match series {
                SeriesId::DiskActive(key)
                | SeriesId::DiskResponse(key)
                | SeriesId::DiskInFlight(key) => key == &d.id,
                _ => false,
            }) {
                entries.push((format!("timing:{}", d.id), d.name.clone()));
            }
            if measured.iter().any(|key| matches!(key, SeriesId::DiskReadLatency(id) | SeriesId::DiskWriteLatency(id) | SeriesId::DiskQueueDepth(id) if id == &d.id)) {
                entries.push((format!("latency:{}", d.id), d.name.clone()));
            }
            if measured.iter().any(|key| matches!(key, SeriesId::DiskReadSize(id) | SeriesId::DiskWriteSize(id) if id == &d.id)) {
                entries.push((format!("size:{}", d.id), d.name.clone()));
            }
            if measured.iter().any(|key| matches!(key, SeriesId::DiskReadErrors(id) | SeriesId::DiskWriteErrors(id) if id == &d.id)) {
                entries.push((format!("errors:{}", d.id), d.name.clone()));
            }
            if measured.iter().any(|key| matches!(key, SeriesId::DiskReadRetries(id) | SeriesId::DiskWriteRetries(id) if id == &d.id)) {
                entries.push((format!("retries:{}", d.id), d.name.clone()));
            }
        }
        Self {
            entries,
            measured,
            single: drives.len() == 1,
        }
    }
    pub fn caption(&self, f: &Fonts, key: &str, name: &str) -> String {
        let Some((view, id)) = key.split_once(':') else {
            return name.into();
        };
        let metric = if view == "errors" {
            f.tr("Disk errors/s").to_owned()
        } else if view == "retries" {
            f.tr("Disk retries/s").to_owned()
        } else if view == "size" {
            f.tr("Average request size").to_owned()
        } else if view == "latency" {
            let queue = self.measured.contains(&SeriesId::DiskQueueDepth(id.into()));
            let latency = self.measured.iter().any(|key| matches!(key, SeriesId::DiskReadLatency(k) | SeriesId::DiskWriteLatency(k) if k == id));
            f.tr(match (queue, latency) {
                (true, true) => "Latency and queue depth",
                (true, false) => "Avg queue depth",
                _ => "Read / write latency",
            })
            .to_owned()
        } else if view == "timing" {
            let mut titles = Vec::new();
            if self.measured.contains(&SeriesId::DiskActive(id.into())) {
                titles.push(f.tr("Active time"));
            }
            if self.measured.contains(&SeriesId::DiskResponse(id.into())) {
                titles.push(f.tr("Response time"));
            }
            if self.measured.contains(&SeriesId::DiskInFlight(id.into())) {
                titles.push(f.tr("In flight"));
            }
            if titles.len() == 3 {
                f.tr("Disk timing").into()
            } else {
                titles.join(" / ")
            }
        } else {
            format!("{} / {}", f.tr("Read"), f.tr("Write"))
        };
        if self.single {
            return metric;
        }
        let drive = if name.is_empty() || name == id {
            id.into()
        } else {
            format!("{name} · {id}")
        };
        format!("{drive} · {metric}")
    }
}
