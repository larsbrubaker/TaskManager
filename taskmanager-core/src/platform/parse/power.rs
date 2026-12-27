//! Power-source reports. Exclude peripherals and weight multiple batteries by energy.
use crate::{
    telemetry::{PowerSample, PowerSource},
    Reading,
};
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        line.strip_prefix("POWER_SUPPLY_")?
            .strip_prefix(key)?
            .strip_prefix('=')
    })
}
fn number(text: &str, key: &str) -> Option<u64> {
    field(text, key)?.parse().ok()
}

fn percentage(packs: &[String]) -> Option<f32> {
    if let [p] = packs {
        if let Some(v) = number(p, "CAPACITY").filter(|v| *v <= 100) {
            return Some(v as f32);
        }
        if let (Some(now), Some(full)) = (number(p, "CHARGE_NOW"), number(p, "CHARGE_FULL")) {
            if full > 0 && now <= full {
                return Some(100. * now as f32 / full as f32);
            }
        }
    }
    let mut total = 0u64;
    let mut remaining = 0u64;
    for p in packs {
        let full = number(p, "ENERGY_FULL")?;
        let now = number(p, "ENERGY_NOW")?;
        if full == 0 || now > full {
            return None;
        }
        remaining = remaining.checked_add(now)?;
        total = total.checked_add(full)?;
    }
    (total > 0).then_some(100. * remaining as f32 / total as f32)
}

/// Each entry is one power supply's uevent, or None when the read failed.
pub fn linux_power(entries: impl IntoIterator<Item = Option<String>>) -> PowerSample {
    let mut p = PowerSample::default();
    let mut packs = Vec::new();
    let mut external = false;
    let mut incomplete = false;
    for entry in entries {
        let Some(text) = entry else {
            incomplete = true;
            continue;
        };
        if field(&text, "SCOPE") == Some("Device") || field(&text, "PRESENT") == Some("0") {
            continue;
        }
        match field(&text, "TYPE") {
            Some("Battery") => packs.push(text),
            Some(kind) if kind == "Mains" || kind.starts_with("USB") || kind == "Wireless" => {
                external |= matches!(field(&text, "ONLINE"), Some("1" | "2"));
            }
            None => incomplete = true,
            _ => {}
        }
    }
    if external {
        p.source = Reading::Value(PowerSource::Ac);
    } else if !incomplete
        && packs
            .iter()
            .any(|s| field(s, "STATUS") == Some("Discharging"))
    {
        p.source = Reading::Value(PowerSource::Battery);
    }
    if !incomplete {
        p.battery_pct = if packs.is_empty() {
            Reading::Unsupported
        } else {
            percentage(&packs).into()
        };
    }
    p
}

/// Decode the battery and line-status bytes from GetSystemPowerStatus.
pub fn windows_power(line: u8, flags: u8, percent: u8) -> PowerSample {
    PowerSample {
        source: match line {
            0 => Reading::Value(PowerSource::Battery),
            1 => Reading::Value(PowerSource::Ac),
            _ => Reading::Unavailable,
        },
        battery_pct: match (flags, percent) {
            (f, _) if f != 255 && f & 128 != 0 => Reading::Unsupported,
            (_, p @ 0..=100) => Reading::Value(f32::from(p)),
            _ => Reading::Unavailable,
        },
        ..PowerSample::default()
    }
}
#[cfg(test)]
#[test]
fn windows_distinguishes_empty_absent_and_unknown_batteries() {
    assert_eq!(windows_power(0, 4, 0).battery_pct, Reading::Value(0.));
    assert_eq!(windows_power(1, 128, 255).battery_pct, Reading::Unsupported);
    let unknown = windows_power(255, 255, 255);
    assert_eq!(unknown.battery_pct, Reading::Unavailable);
    assert_eq!(unknown.source, Reading::Unavailable);
    assert_eq!(
        windows_power(1, 8, 42).source,
        Reading::Value(PowerSource::Ac)
    );
}

#[test]
fn linux_never_reports_an_incomplete_pack_total() {
    let event = "POWER_SUPPLY_TYPE=Battery\nPOWER_SUPPLY_CAPACITY=63\n";
    assert_eq!(
        linux_power([Some(event.to_owned())]).battery_pct,
        Reading::Value(63.)
    );
    assert_eq!(
        linux_power([Some(event.to_owned()), None]).battery_pct,
        Reading::Unavailable
    );
}

/// System power from the SMC's PSTR key. Only consume known encodings.
/// A powered computer cannot measure zero total draw. Reject sentinels
/// and invalid data instead of drawing a drop to zero.
pub fn system_watts(kind: [u8; 4], bytes: &[u8]) -> Option<f32> {
    scalar(kind, bytes).filter(|watts| watts.is_finite() && *watts > 0.)
}

fn scalar(kind: [u8; 4], bytes: &[u8]) -> Option<f32> {
    match &kind {
        b"flt " => Some(f32::from_le_bytes(bytes.try_into().ok()?)),
        b"sp78" => Some(f32::from(i16::from_be_bytes(bytes.try_into().ok()?)) / 256.),
        _ => None,
    }
}

/// Hardware monitoring range. Some disconnected probes report a finite
/// sentinel far below absolute zero. Keep real subzero measurements.
pub fn component_celsius(value: f32) -> Option<f32> {
    (-100.0..=200.).contains(&value).then_some(value)
}

/// Unpopulated SMC die keys may report zero. They cannot establish a
/// minimum or maximum for an operating chip.
pub fn die_celsius(kind: [u8; 4], bytes: &[u8]) -> Option<f32> {
    scalar(kind, bytes).filter(|v| *v > 0. && *v <= 150.)
}

pub fn fan_rpm(kind: [u8; 4], bytes: &[u8]) -> Option<f32> {
    let rpm = match &kind {
        b"flt " => scalar(kind, bytes)?,
        b"fpe2" => f32::from(u16::from_be_bytes(bytes.try_into().ok()?)) / 4.,
        _ => return None,
    };
    (0.0..=30000.).contains(&rpm).then_some(rpm)
}

#[test]
fn temperature_sentinels_and_stopped_fans_are_distinct() {
    assert_eq!(component_celsius(-9201.143), None);
    assert_eq!(component_celsius(-3.), Some(-3.));
    assert_eq!(component_celsius(0.), Some(0.));
    assert_eq!(die_celsius(*b"flt ", &0f32.to_le_bytes()), None);
    assert_eq!(die_celsius(*b"flt ", &71.25f32.to_le_bytes()), Some(71.25));
    assert_eq!(fan_rpm(*b"flt ", &0f32.to_le_bytes()), Some(0.));
    assert_eq!(fan_rpm(*b"fpe2", &10000u16.to_be_bytes()), Some(2500.));
    for invalid in [f32::NAN, f32::INFINITY, -1., 65535.] {
        assert_eq!(fan_rpm(*b"flt ", &invalid.to_le_bytes()), None);
        assert_eq!(die_celsius(*b"flt ", &invalid.to_le_bytes()), None);
    }
    assert_eq!(fan_rpm(*b"sp78", &[0, 1]), None);
    assert_eq!(fan_rpm(*b"flt ", &[0, 1]), None);
}

#[test]
fn smc_watts_require_an_exact_type_and_payload() {
    assert_eq!(
        system_watts(*b"flt ", &12.625f32.to_le_bytes()),
        Some(12.625)
    );
    assert_eq!(system_watts(*b"sp78", &[28, 128]), Some(28.5));
    for v in [f32::INFINITY, f32::NAN, -1., 0.] {
        assert_eq!(system_watts(*b"flt ", &v.to_le_bytes()), None);
    }
    assert_eq!(system_watts(*b"sp78", &[255, 255]), None);
    assert_eq!(system_watts(*b"flt ", &[1, 2]), None);
    assert_eq!(system_watts(*b"ui32", &4u32.to_be_bytes()), None);
}
