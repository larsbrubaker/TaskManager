//! One retained IOKit service per accelerator. Sample all related counters from
//! a single PerformanceStatistics dictionary, without spawning ioreg each tick.
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};
use taskmanager_core::{
    telemetry::{GpuEngines, GpuInfo, GpuSample},
    Reading,
};

use super::super::macos::registry::Object;

#[derive(Default)]
pub struct Sampler(Vec<(GpuInfo, Object)>);
impl Sampler {
    pub fn discover(&mut self) -> Vec<GpuInfo> {
        self.0.clear();
        for service in Object::services(c"IOAccelerator") {
            let Some(id) = service.id() else { continue };
            let name = service
                .property("model")
                .and_then(|v| v.downcast_ref::<CFString>().map(ToString::to_string))
                .unwrap_or_else(|| "GPU".into());
            let cores = service
                .property("gpu-core-count")
                .and_then(|v| v.downcast_ref::<CFNumber>()?.as_i64())
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| *v > 0)
                .into();
            self.0.push((GpuInfo { id, name, cores }, service));
        }
        self.0.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        self.0.iter().map(|(info, _)| info.clone()).collect()
    }
    pub fn sample(&self) -> Vec<GpuSample> {
        self.0
            .iter()
            .map(|(info, service)| {
                let stats = service.property("PerformanceStatistics");
                let dictionary = stats
                    .as_deref()
                    .and_then(|v| v.downcast_ref::<CFDictionary>());
                // SAFETY: IORegistry property dictionaries contain CFString keys
                // and CF property list values. Check each value's dynamic type.
                let dict: Option<&CFDictionary<CFString, CFType>> =
                    dictionary.map(|d| unsafe { d.cast_unchecked() });
                let get = |key: &str| dict?.get(&CFString::from_str(key));
                let percent = |key: &str| -> Reading<f32> {
                    get(key)
                        .and_then(|v| v.downcast_ref::<CFNumber>()?.as_f64())
                        .filter(|v| (0.0..=100.).contains(v))
                        .map(|v| v as f32)
                        .into()
                };
                let renderer_pct = percent("Renderer Utilization %");
                let tiler_pct = percent("Tiler Utilization %");
                let engines =
                    (renderer_pct.is_value() || tiler_pct.is_value()).then_some(GpuEngines {
                        renderer_pct,
                        tiler_pct,
                    });
                let memory_used = get("In use system memory")
                    .and_then(|v| v.downcast_ref::<CFNumber>()?.as_i64())
                    .and_then(|n| u64::try_from(n).ok())
                    .into();
                GpuSample {
                    queues: Default::default(),
                    shared_used: None,
                    shared_limit: None,
                    id: info.id.clone(),
                    util_pct: percent("Device Utilization %"),
                    engines,
                    memory_used,
                    memory_total: Reading::Unsupported,
                }
            })
            .collect()
    }
}
