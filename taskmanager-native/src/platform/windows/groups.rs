//! Processor Information covers every group. Load, privileged time and the
//! system queue are collected together, without changing thread affinity.
use super::pdh;
use crate::platform::topology::{self, grouped::Layout};
use taskmanager_core::{
    telemetry::{CpuInfo, CpuSample},
    Reading,
};

pub(super) struct Sampler {
    pub(super) layout: Layout,
    query: Option<pdh::Query<4>>,
}

impl Sampler {
    pub(super) fn discover() -> Option<Self> {
        if !topology::multiple_groups() {
            return None;
        }
        let mut cpu = CpuInfo::default();
        topology::windows(&mut cpu);
        Some(Self::new(&cpu))
    }

    pub(super) fn new(cpu: &CpuInfo) -> Self {
        let mut nodes = cpu.numa_nodes.clone();
        nodes.sort_unstable();
        Self {
            layout: Layout::new(cpu.logical_cores, nodes),
            query: pdh::Query::new([
                r"\Processor Information(*)\% Processor Time",
                r"\Processor Information(*)\% Privileged Time",
                r"\System\Processor Queue Length",
                r"\Processor Information(*)\Processor Frequency",
            ]),
        }
    }

    pub(super) fn sample(
        &mut self,
        demand: &mut Reading<u32>,
        issues: &mut Vec<String>,
    ) -> CpuSample {
        *demand = Reading::Unavailable;
        if let Some(q) = self.query.as_mut() {
            let ready = q.collect();
            *demand = q.raw_total(2).and_then(|n| u32::try_from(n).ok()).into();
            if ready {
                let mut sample = self.layout.sample(q.rows(0), q.rows(1));
                sample.frequency_mhz = self.layout.frequency(q.totals(3)).into();
                if !sample.total_pct.is_value()
                    || sample.per_cpu.iter().any(|c| !c.util_pct.is_value())
                {
                    issues.push("Incomplete Windows processor counters".into());
                }
                return sample;
            }
            if q.primed() {
                return self.layout.sample(Vec::new(), Vec::new());
            }
        }
        issues.push("Windows Processor Information unavailable".into());
        self.layout.sample(Vec::new(), Vec::new())
    }
}

#[cfg(test)]
#[test]
fn windows_processor_information_matches_active_cpu_inventory() {
    use crate::platform::native_platform;
    use taskmanager_core::TelemetryProvider;
    if std::env::var_os("TASKMANAGER_CHECK_PDH").is_none() {
        return;
    }
    let (mut provider, _) = native_platform();
    let info = provider.machine_info();
    let count = topology::windows_total().unwrap();
    assert_eq!(info.cpu.logical_cores, count);
    assert_eq!(info.cpu.numa_nodes.len(), count);
    // Exercise the multi-group sampler even on a single-group hosted runner.
    provider.kernel.grouped = Some(Sampler::new(&info.cpu));
    let mut issues = Vec::new();
    let first = provider.sample_cpu(false, &mut issues);
    assert_eq!(first.per_cpu.len(), count);
    assert!(first.total_pct.is_unavailable());
    assert!(first.per_cpu.iter().all(|c| c.util_pct.is_unavailable()));
    assert!(provider.kernel.demand.is_value());
    std::thread::sleep(std::time::Duration::from_secs(1));
    let second = provider.sample_cpu(true, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(second.per_cpu.len(), count);
    let total = second.total_pct.into_value().unwrap();
    assert!(second.kernel_pct.into_value().unwrap() <= total);
    let frequency = second.frequency_mhz;
    let mut sum = 0.;
    for core in second.per_cpu {
        let load = core.util_pct.into_value().unwrap();
        assert!(core.kernel_pct.into_value().unwrap() <= load);
        sum += load;
    }
    let mean = sum / count as f32;
    eprintln!("Processor Information: {count} logical CPUs, mean {mean:.2}%, total {total:.2}%, clock {frequency:?}");
    assert!((mean - total).abs() < 2.);
}
