//! Synthetic hardware tables including mixed devices and incomplete firmware.
use super::*;
use crate::Reading::{Unavailable, Value};

fn array(handle: u16, count: u16, usage: u8) -> Vec<u8> {
    let mut r = vec![0; 17];
    r[..2].copy_from_slice(&[16, 15]);
    r[2..4].copy_from_slice(&handle.to_le_bytes());
    r[5] = usage;
    r[13..15].copy_from_slice(&count.to_le_bytes());
    r
}

fn dimm(array: u16, handle: u16, size: u16, speed: u16) -> Vec<u8> {
    let mut r = vec![0; 0x5c];
    r[..2].copy_from_slice(&[17, 0x5c]);
    r[2..4].copy_from_slice(&handle.to_le_bytes());
    r[4..6].copy_from_slice(&array.to_le_bytes());
    r[12..14].copy_from_slice(&size.to_le_bytes());
    r[14] = 9;
    r[18] = 0x22;
    r[21..23].copy_from_slice(&6400u16.to_le_bytes());
    r[32..34].copy_from_slice(&speed.to_le_bytes());
    r.extend_from_slice(b"Bank 1\0Asset\0\0");
    r
}

const END: [u8; 6] = [127, 4, 255, 255, 0, 0];

#[test]
fn counts_system_arrays_and_ignores_empty_slots_and_video_ram() {
    let mut other = dimm(5, 6, 8192, 2400);
    other[18] = 0x1a;
    let table = [
        other,
        array(5, 1, 4),
        dimm(1, 2, 16384, 5600),
        array(1, 2, 3),
        dimm(1, 3, 0, 0),
        array(10, 1, 3),
        dimm(10, 11, 16384, 5600),
        END.to_vec(),
    ]
    .concat();
    let m = smbios(&table).unwrap();
    assert_eq!(m.kind, Value("DDR5".into()));
    assert_eq!(m.speed_mts, Value(5600));
    assert_eq!(m.form_factor, Value("DIMM".into()));
    assert_eq!((m.slots_used, m.slots_total), (Value(2), Value(3)));
    assert_eq!(m.total, Unavailable);
    let mut raw = vec![0, 3, 4, 0];
    raw.extend_from_slice(&(table.len() as u32).to_le_bytes());
    raw.extend_from_slice(&table);
    assert_eq!(raw_smbios(&raw), Some(m));
    raw.pop();
    assert!(raw_smbios(&raw).is_none());
    for cut in 0..table.len() {
        assert!(smbios(&table[..cut]).is_none());
    }
}

#[test]
fn partial_or_inconsistent_arrays_never_imply_empty_slots() {
    for size in [0xffff, 0x7fff, 0] {
        assert!(smbios(&[array(1, 1, 3), dimm(1, 2, size, 3200), END.to_vec()].concat()).is_none());
    }
    let d = dimm(1, 2, 1024, 0);
    assert!(smbios(&[array(1, 2, 3), d.clone(), END.to_vec()].concat()).is_none());
    assert!(smbios(&[array(1, 2, 3), d.clone(), d.clone(), END.to_vec()].concat()).is_none());
    let mut m = dimm(1, 3, 2048, 3200);
    m[18] = 0x1a;
    let result = smbios(&[array(1, 2, 3), d, m, END.to_vec()].concat()).unwrap();
    assert_eq!(result.slots_used, Value(2));
    assert_eq!(result.kind, Unavailable);
    assert_eq!(result.speed_mts, Unavailable);
}

#[test]
fn soldered_devices_and_extended_speed_do_not_imply_sockets() {
    let mut d = dimm(1, 2, 0x7fff, 0xffff);
    d[14] = 11;
    d[18] = 0x23;
    d[28..32].copy_from_slice(&65536u32.to_le_bytes());
    d[88..92].copy_from_slice(&66000u32.to_le_bytes());
    let result = smbios(&[array(1, 1, 3), d, END.to_vec()].concat()).unwrap();
    assert_eq!(result.kind, Value("LPDDR5".into()));
    assert_eq!(result.speed_mts, Value(66000));
    assert_eq!(result.slots_total, Unavailable);
    assert_eq!(result.slots_used, Unavailable);
}

#[test]
fn profiler_distinguishes_memory_technology_from_clock_and_package_count() {
    let apple =
        profiler(br#"{"SPMemoryDataType":[{"dimm_type":"LPDDR5","SPMemoryDataType":"24 GB"}]}"#)
            .unwrap();
    assert_eq!(apple.kind, Value("LPDDR5".into()));
    assert_eq!(apple.slots_total, Unavailable);
    let banks = profiler(br#"{"SPMemoryDataType":[{"_items":[{"dimm_type":"DDR4","dimm_speed":"2667 MHz"},{"dimm_size":"empty"}]}]}"#).unwrap();
    assert_eq!(banks.kind, Value("DDR4".into()));
    assert_eq!(banks.speed_mts, Unavailable);
    assert!(profiler(b"{}").is_none());
    assert!(profiler(b"invalid").is_none());
}
