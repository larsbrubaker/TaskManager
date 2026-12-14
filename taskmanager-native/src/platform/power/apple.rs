//! IOKit supplies one consistent source snapshot. Only internal batteries
//! contribute to charge, never attached UPSes or peripheral batteries.
use super::*;
use objc2::runtime::NSObjectProtocol;
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFString, CFType};
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState as State};
use objc2_io_kit::*;
use taskmanager_core::{
    telemetry::{PowerSource, ThermalState},
    Reading,
};

pub fn sample() -> PowerSample {
    let thermal_state =
        objc2::rc::autoreleasepool(|_| match NSProcessInfo::processInfo().thermalState() {
            State::Nominal => Reading::Value(ThermalState::Nominal),
            State::Fair => Reading::Value(ThermalState::Fair),
            State::Serious => Reading::Value(ThermalState::Serious),
            State::Critical => Reading::Value(ThermalState::Critical),
            _ => Reading::Unavailable,
        });
    let low_power_mode = objc2::rc::autoreleasepool(|_| {
        let info = NSProcessInfo::processInfo();
        info.respondsToSelector(objc2::sel!(isLowPowerModeEnabled))
            .then(|| info.isLowPowerModeEnabled())
    });
    let mut power = PowerSample {
        low_power_mode,
        thermal_state,
        ..PowerSample::default()
    };
    let Some(info) = IOPSCopyPowerSourcesInfo() else {
        return power;
    };
    // SAFETY: info is a retained IOPS snapshot for both queries.
    let source = unsafe { IOPSGetProvidingPowerSourceType(Some(&info)) };
    power.source = match source.as_deref().map(ToString::to_string).as_deref() {
        Some("AC Power") => Reading::Value(PowerSource::Ac),
        Some("Battery Power") => Reading::Value(PowerSource::Battery),
        _ => Reading::Unavailable,
    };
    power.battery_pct = charge(&info).unwrap_or_default();
    power
}

fn charge(info: &CFType) -> Option<Reading<f32>> {
    // SAFETY: The caller passes the live result of IOPSCopyPowerSourcesInfo.
    // IOKit returns an array of CFType source handles owned by this snapshot.
    let list = unsafe { IOPSCopyPowerSourcesList(Some(info)) }?;
    let sources: &CFArray<CFType> = unsafe { list.cast_unchecked() };
    let mut current = 0.;
    let mut full = 0.;
    for ps in sources.iter() {
        // SAFETY: ps is from the same snapshot. Its description is a CFString
        // keyed property dictionary. Check the dynamic type of each value.
        let dict = unsafe { IOPSGetPowerSourceDescription(Some(info), Some(&ps)) }?;
        let props: &CFDictionary<CFString, CFType> = unsafe { dict.cast_unchecked() };
        let get = |key: &std::ffi::CStr| props.get(&CFString::from_str(key.to_str().ok()?));
        if get(kIOPSTypeKey)?.downcast_ref::<CFString>()?.to_string() != "InternalBattery" {
            continue;
        }
        if let Some(present) = get(kIOPSIsPresentKey) {
            if !present.downcast_ref::<CFBoolean>()?.as_bool() {
                continue;
            }
        }
        let number = |key| get(key)?.downcast_ref::<CFNumber>()?.as_f64();
        let now = number(kIOPSCurrentCapacityKey)?;
        let max = number(kIOPSMaxCapacityKey)?;
        if !max.is_finite() || max <= 0. || !(0.0..=max).contains(&now) {
            return None;
        }
        current += now;
        full += max;
    }
    Some(if full > 0. {
        Reading::Value((current / full * 100.) as f32)
    } else {
        Reading::Unsupported
    })
}

#[cfg(test)]
#[test]
fn host_power_snapshot() {
    let p = sample();
    eprintln!("Power readings {p:?}");
    assert!(p.thermal_state.is_value());
    if let Reading::Value(pct) = p.battery_pct {
        assert!((0.0..=100.).contains(&pct));
    }
    assert!(!p.system_w.is_value());
}
