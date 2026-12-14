//! Memory inventory from System Profiler and SMBIOS (DMTF DSP0134,
//! sections 7.17–7.18). Never replace the OS measurement of usable RAM.
//! Only read hardware attributes, not serial numbers or asset tags.
use crate::telemetry::MemoryInfo;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Module<'a> {
    kind: Option<&'a str>,
    form: Option<&'a str>,
    speed: Option<u32>,
}

/// Accept a single machine-wide value only if all installed devices report it.
fn shared<'a, T: PartialEq + Copy>(
    modules: &[Module<'a>],
    field: impl Fn(&Module<'a>) -> Option<T>,
) -> Option<T> {
    let value = field(modules.first()?)?;
    modules
        .iter()
        .all(|m| field(m) == Some(value))
        .then_some(value)
}

fn summarize(modules: &[Module], slots: Option<u32>) -> MemoryInfo {
    MemoryInfo {
        kind: shared(modules, |m| m.kind).map(str::to_owned).into(),
        form_factor: shared(modules, |m| m.form).map(str::to_owned).into(),
        speed_mts: shared(modules, |m| m.speed).into(),
        slots_used: slots.map(|_| modules.len() as u32).into(),
        slots_total: slots.into(),
        ..Default::default()
    }
}

/// Apple silicon reports a top-level type. Modular systems can report a
/// nested bank list instead. Do not infer slots from the top-level summary.
pub fn profiler(bytes: &[u8]) -> Option<MemoryInfo> {
    let json: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let mut modules = Vec::new();
    for group in json.get("SPMemoryDataType")?.as_array()? {
        let rows = match group.get("_items") {
            Some(list) => list.as_array()?.as_slice(),
            None => std::slice::from_ref(group),
        };
        for r in rows {
            if matches!(
                r.get("dimm_size").and_then(|v| v.as_str()),
                Some("empty" | "Empty" | "dimm_empty")
            ) {
                continue;
            }
            let kind = r
                .get("dimm_type")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| v.contains("DDR") && v.len() <= 32 && !v.chars().any(char::is_control));
            let speed = r
                .get("dimm_speed")
                .and_then(|v| v.as_str())
                .and_then(|s| s.trim().strip_suffix("MT/s"))
                .and_then(|s| s.trim().parse().ok())
                .filter(|n| *n > 0);
            modules.push(Module {
                kind,
                speed,
                form: None,
            });
        }
    }
    (!modules.is_empty()).then(|| summarize(&modules, None))
}

fn word(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn dword(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Windows RawSMBIOSData wraps the same table Linux exports through sysfs.
pub fn raw_smbios(buf: &[u8]) -> Option<MemoryInfo> {
    let payload = buf.get(8..)?;
    if dword(buf, 4)? as usize != payload.len() {
        return None;
    }
    smbios(payload)
}

fn module(r: &[u8]) -> Module<'static> {
    let kind = match r[0x12] {
        0x12 => Some("DDR"),
        0x13 => Some("DDR2"),
        0x14 => Some("DDR2 FB-DIMM"),
        0x18 => Some("DDR3"),
        0x1a => Some("DDR4"),
        0x1b => Some("LPDDR"),
        0x1c => Some("LPDDR2"),
        0x1d => Some("LPDDR3"),
        0x1e => Some("LPDDR4"),
        0x22 => Some("DDR5"),
        0x23 => Some("LPDDR5"),
        _ => None,
    };
    let form = match r[0x0e] {
        3 => Some("SIMM"),
        5 => Some("Chip"),
        9 => Some("DIMM"),
        11 => Some("Row of chips"),
        12 => Some("RIMM"),
        13 => Some("SODIMM"),
        15 => Some("FB-DIMM"),
        16 => Some("Die"),
        _ => None,
    };
    // The speed at 0x15 is the maximum rating, not the configured rate.
    let speed = match word(r, 0x20) {
        None | Some(0) => None,
        Some(0xffff) => dword(r, 0x58).filter(|n| (65535..=0x7fffffff).contains(n)),
        Some(n) => Some(u32::from(n)),
    };
    Module { kind, form, speed }
}

/// Match devices to system-memory arrays, regardless of record order.
/// Require an end marker and complete array membership before publishing.
pub fn smbios(mut bytes: &[u8]) -> Option<MemoryInfo> {
    let mut arrays = BTreeMap::new();
    let mut devices = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        let len = *bytes.get(1)? as usize;
        if len < 4 {
            return None;
        }
        let record = bytes.get(..len)?;
        let strings = bytes.get(len..)?;
        let end = strings.windows(2).position(|p| p == [0, 0])?;
        bytes = &strings[end + 2..];
        let handle = word(record, 2)?;
        match record[0] {
            16 if *record.get(5)? == 3 => {
                let slots = word(record, 13)?;
                if slots == 0 || arrays.insert(handle, slots).is_some() {
                    return None;
                }
            }
            17 => {
                if !seen.insert(handle) {
                    return None;
                }
                devices.push(record);
            }
            127 => break,
            _ => {}
        }
    }
    let mut modules = Vec::new();
    let mut slots = 0u32;
    for r in devices {
        let Some(left) = arrays.get_mut(&word(r, 4)?) else {
            continue;
        };
        *left = left.checked_sub(1)?;
        slots += 1;
        if r.len() < 0x15 {
            return None;
        }
        match word(r, 12)? {
            0 => continue,
            0xffff => return None,
            0x7fff if dword(r, 0x1c)? & 0x7fffffff == 0 => return None,
            _ => modules.push(module(r)),
        }
    }
    if modules.is_empty() || arrays.values().any(|&left| left != 0) {
        return None;
    }
    let socketed = modules.iter().all(|m| {
        matches!(
            m.form,
            Some("DIMM" | "SODIMM" | "SIMM" | "RIMM" | "FB-DIMM")
        )
    });
    Some(summarize(&modules, socketed.then_some(slots)))
}

#[cfg(test)]
mod tests;
