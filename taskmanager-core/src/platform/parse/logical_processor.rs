//! Parser for the buffer Windows' `GetLogicalProcessorInformationEx(RelationCache)` fills:
//! a packed run of variable-size `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` records, one per
//! cache instance.
//!
//! The native Windows platform makes the call and hands the bytes here, so the walk (which
//! must trust each record's `Size` and never read past the buffer) is pure and tested on
//! every OS. Layout (little-endian, from the Windows SDK):
//!
//! ```text
//! +0  Relationship: i32   (RelationCache = 2)
//! +4  Size: u32           (bytes in this record, header included)
//! +8  CACHE_RELATIONSHIP: Level u8, Associativity u8, LineSize u16,
//! +12                     CacheSize u32,
//! +16                     Type i32 (0 unified, 1 instruction, 2 data, 3 trace)
//! ```

use super::sysfs::{CacheSums, CacheTotals};

/// `LOGICAL_PROCESSOR_RELATIONSHIP::RelationCache`.
const RELATION_CACHE: i32 = 2;
/// `PROCESSOR_CACHE_TYPE::CacheTrace`: not a data cache; not counted.
const CACHE_TRACE: i32 = 3;
/// Bytes up to and including the cache `Type` field.
const MIN_CACHE_RECORD: usize = 20;

/// Sum the cache records in `buf` per level (L1 adds data and instruction caches). Stops
/// at the first malformed record (a `Size` too small or running past the buffer).
pub fn parse_logical_processor_caches(buf: &[u8]) -> CacheTotals {
    let read_i32 = |at: usize| -> Option<i32> {
        Some(i32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
    };
    let read_u32 = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
    };
    let mut sums = CacheSums::new();
    let mut offset = 0usize;
    while offset < buf.len() {
        let (Some(RELATION_CACHE), Some(size), Some(&level)) =
            (read_i32(offset), read_u32(offset + 4), buf.get(offset + 8))
        else {
            // Without a level there is no way to know which total is partial.
            return CacheTotals::default();
        };
        let size = size as usize;
        if size < 9 || level == 0 {
            return CacheTotals::default();
        }
        if size < MIN_CACHE_RECORD || size > buf.len() - offset {
            sums.invalidate(level);
            break;
        }
        match read_i32(offset + 16) {
            Some(CACHE_TRACE) => {}
            Some(0..=2) => sums.add(level, u64::from(read_u32(offset + 12).unwrap_or(0))),
            _ => sums.invalidate(level),
        }
        offset += size;
    }
    sums.finish()
}

/// Count complete RelationProcessorPackage records, not affinity masks.
/// A package can span multiple processor groups. Reject partial inventories
/// instead of treating a truncated last package as a smaller machine.
pub fn processor_packages(mut buf: &[u8], pointer_bytes: usize) -> Option<usize> {
    let affinity_bytes = match pointer_bytes {
        4 | 8 => pointer_bytes + 8,
        _ => return None,
    };
    let mut count = 0;
    while !buf.is_empty() {
        let header = buf.get(..32)?;
        let relation = i32::from_le_bytes(header[..4].try_into().ok()?);
        let size = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
        let groups = u16::from_le_bytes(header[30..32].try_into().ok()?) as usize;
        if relation != 3 || groups == 0 || size < 32 + groups * affinity_bytes {
            return None;
        }
        buf = buf.get(size..)?;
        count += 1;
    }
    (count > 0).then_some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_count_is_independent_of_group_count_and_rejects_partial_data() {
        for width in [4, 8] {
            let package = |groups: u16| {
                let size = 32 + usize::from(groups) * (width + 8);
                let mut r = vec![0; size];
                r[..4].copy_from_slice(&3i32.to_le_bytes());
                r[4..8].copy_from_slice(&(size as u32).to_le_bytes());
                r[30..32].copy_from_slice(&groups.to_le_bytes());
                r
            };
            let mut data = [package(2), package(1)].concat();
            assert_eq!(processor_packages(&data, width), Some(2));
            data.pop();
            assert_eq!(processor_packages(&data, width), None);
            let mut invalid = package(1);
            invalid[30] = 2;
            assert_eq!(processor_packages(&invalid, width), None);
            assert_eq!(processor_packages(&package(0), width), None);
            assert_eq!(processor_packages(&record(1, 4096, 0), width), None);
            assert_eq!(processor_packages(&[], width), None);
        }
    }

    /// One cache record as Windows lays it out (48 bytes, like the real thing).
    fn record(level: u8, size: u32, kind: i32) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&RELATION_CACHE.to_le_bytes());
        r.extend_from_slice(&48u32.to_le_bytes());
        r.push(level);
        r.push(8); // associativity
        r.extend_from_slice(&64u16.to_le_bytes()); // line size
        r.extend_from_slice(&size.to_le_bytes());
        r.extend_from_slice(&kind.to_le_bytes());
        r.resize(48, 0);
        r
    }

    #[test]
    fn sums_each_cache_instance_by_level() {
        let mut buf = Vec::new();
        for _core in 0..2 {
            buf.extend(record(1, 48 * 1024, 2));
            buf.extend(record(1, 32 * 1024, 1));
            buf.extend(record(2, 1280 * 1024, 0));
        }
        buf.extend(record(3, 24 << 20, 0));
        buf.extend(record(1, 12 * 1024, CACHE_TRACE));
        let totals = parse_logical_processor_caches(&buf);
        assert_eq!(totals.l1, Some(2 * (48 + 32) * 1024));
        assert_eq!(totals.l2, Some(2 * 1280 * 1024));
        assert_eq!(totals.l3, Some(24 << 20));
    }

    #[test]
    fn truncated_or_empty_last_instance_cannot_leave_a_partial_total() {
        let prefix = [record(1, 32768, 2), record(2, 4 << 20, 0)].concat();
        let bad = record(2, 4 << 20, 0);
        for tail in [&bad[..10], &bad[..47], &record(2, 0, 0)[..]] {
            let totals = parse_logical_processor_caches(&[&prefix[..], tail].concat());
            assert_eq!(totals.l2, None);
            assert_eq!(totals.l1, Some(32768));
        }
        assert_eq!(
            parse_logical_processor_caches(&[&prefix[..], &bad[..8]].concat()),
            CacheTotals::default()
        );
    }

    #[test]
    fn malformed_records_stop_the_walk_without_overrunning() {
        let mut buf = record(2, 4 << 20, 0);
        let mut bad = record(3, 8 << 20, 0);
        bad[4..8].copy_from_slice(&4000u32.to_le_bytes()); // runs past the end
        buf.extend(bad);
        let totals = parse_logical_processor_caches(&buf);
        assert_eq!(totals.l2, Some(4 << 20));
        assert_eq!(totals.l3, None);
        assert_eq!(parse_logical_processor_caches(&[]), CacheTotals::default());
        assert_eq!(
            parse_logical_processor_caches(&[2, 0, 0]),
            CacheTotals::default()
        );
        let mut zero = record(1, 1, 2);
        zero[4..8].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            parse_logical_processor_caches(&zero),
            CacheTotals::default()
        );
    }
}
