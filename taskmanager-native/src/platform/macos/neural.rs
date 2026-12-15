//! Read static Neural Engine inventory on discovery only. The core count
//! says nothing about current power state, residency or independently gated blocks.
use super::registry::Object;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};
use taskmanager_core::{telemetry::NpuInfo, Reading};

pub(crate) fn inventory() -> Vec<NpuInfo> {
    let mut devices = Vec::new();
    for service in Object::services(c"H11ANEIn") {
        let Some(id) = service.id() else { continue };
        let Some(properties) = service.property("DeviceProperties") else {
            continue;
        };
        let Some(dict) = properties.downcast_ref::<CFDictionary>() else {
            continue;
        };
        // SAFETY: IOKit property dictionaries have CFString keys and CF
        // property-list values. Check the numeric type before conversion.
        let dict: &CFDictionary<CFString, CFType> = unsafe { dict.cast_unchecked() };
        let cores = dict
            .get(&CFString::from_str("ANEDevicePropertyNumANECores"))
            .and_then(|v| v.downcast_ref::<CFNumber>()?.as_i64())
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0);
        if let Some(n) = cores {
            devices.push(NpuInfo {
                id,
                name: "Apple Neural Engine".into(),
                cores: Reading::Value(n),
                blocks: Reading::Unsupported,
            });
        }
    }
    devices.sort_by(|a, b| a.id.cmp(&b.id));
    devices
}
