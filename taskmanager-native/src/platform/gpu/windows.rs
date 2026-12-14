//! DXGI provides hardware identity and capacity. One persistent PDH query
//! samples engine and memory counters together on the telemetry worker.
use std::collections::{HashMap, HashSet};
use taskmanager_core::{
    platform::parse::gpu::{memory, process_load, utilization},
    telemetry::{GpuInfo, GpuSample},
    ProcessKey, ProcessTable, Reading,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};

struct Adapter {
    luid: u64,
    info: GpuInfo,
    dedicated: Reading<u64>,
    shared_limit: Option<u64>,
}

fn adapters() -> Vec<Adapter> {
    // SAFETY: IDXGIFactory1 is the interface requested and returned by DXGI.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return vec![];
    };
    let mut devices = Vec::new();
    for index in 0.. {
        // SAFETY: owned factory and adapter interfaces remain live through the calls.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let name = String::from_utf16_lossy(
            desc.Description
                .split(|c| *c == 0)
                .next()
                .unwrap_or_default(),
        );
        let luid = ((desc.AdapterLuid.HighPart as u64) << 32) | u64::from(desc.AdapterLuid.LowPart);
        let info = GpuInfo {
            id: format!("dxgi-{luid:016x}"),
            name,
            cores: Reading::Unsupported,
        };
        let dedicated = desc
            .DedicatedVideoMemory
            .saturating_add(desc.DedicatedSystemMemory);
        devices.push(Adapter {
            luid,
            info,
            shared_limit: (desc.SharedSystemMemory > 0).then_some(desc.SharedSystemMemory as u64),
            dedicated: if dedicated == 0 {
                Reading::Unsupported
            } else {
                Reading::Value(dedicated as u64)
            },
        });
    }
    devices
}

type Query = super::super::windows::pdh::Query<3>;

#[derive(Default)]
pub struct Sampler {
    devices: Vec<Adapter>,
    query: Option<Query>,
    previous: HashSet<ProcessKey>,
    loads: HashMap<u32, f32>,
}

impl Sampler {
    pub fn discover(&mut self) -> Vec<GpuInfo> {
        self.devices = adapters();
        if self.query.is_none() && !self.devices.is_empty() {
            self.query = Query::new([
                r"\GPU Engine(*)\Utilization Percentage",
                r"\GPU Adapter Memory(*)\Dedicated Usage",
                r"\GPU Adapter Memory(*)\Shared Usage",
            ]);
        }
        self.devices.iter().map(|a| a.info.clone()).collect()
    }
    pub fn sample(&mut self) -> Vec<GpuSample> {
        let ready = self.query.as_mut().is_some_and(Query::collect);
        let q = self.query.as_ref().filter(|q| q.primed());
        let mut busy = q
            .filter(|_| ready)
            .map(|q| utilization(q.rows(0)))
            .unwrap_or_default();
        self.loads = busy.processes;
        let dedicated = q.map(|q| memory(q.rows(1))).unwrap_or_default();
        let shared = q.map(|q| memory(q.rows(2))).unwrap_or_default();
        self.devices
            .iter()
            .map(|a| {
                let queues = busy.adapters.remove(&a.luid).unwrap_or_default();
                GpuSample {
                    id: a.info.id.clone(),
                    util_pct: queues.values().copied().reduce(f32::max).into(),
                    queues,
                    memory_used: dedicated.get(&a.luid).copied().into(),
                    memory_total: a.dedicated,
                    shared_limit: a.shared_limit,
                    shared_used: Some(shared.get(&a.luid).copied().into()),
                    engines: None,
                }
            })
            .collect()
    }

    pub fn annotate(
        &mut self,
        table: ProcessTable,
        fallback: &HashSet<ProcessKey>,
    ) -> ProcessTable {
        let mut rows = table.into_rows();
        let mut next = HashSet::with_capacity(rows.len());
        for row in &mut rows {
            if !fallback.contains(&row.key) {
                row.gpu_pct = process_load(&self.previous, row.key, &self.loads);
                next.insert(row.key);
            }
        }
        self.previous = next;
        ProcessTable::new(rows)
    }
    pub fn reset_processes(&mut self) {
        self.previous.clear();
    }
}
