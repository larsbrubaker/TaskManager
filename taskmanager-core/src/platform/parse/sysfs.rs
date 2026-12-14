//! Parsers for Linux `/sys` text: CPU cache descriptions
//! (`/sys/devices/system/cpu/cpu*/cache/index*/{level,type,size,shared_cpu_list}`) and
//! network interface link speed (`/sys/class/net/<if>/speed`).
//!
//! The native Linux platform reads the files; the parsing and the package totals
//! (`CpuInfo::l1`/`l2`/`l3` are totals across the package, and every CPU sharing a cache
//! lists it, so instances must be de-duplicated) are pure and tested here.

use std::collections::HashMap;

/// One `cache/indexN` directory as read for one CPU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntry {
    /// `level`: 1, 2, 3.
    pub level: u8,
    /// `type`: `Data`, `Instruction` or `Unified`.
    pub kind: String,
    /// `size` in bytes.
    pub size: u64,
    /// `shared_cpu_list` (`0-3`, `0,8`): identifies the cache instance.
    pub shared_cpu_list: String,
}

/// Total cache per level across the package, bytes (`None`: no such level).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheTotals {
    pub l1: Option<u64>,
    pub l2: Option<u64>,
    pub l3: Option<u64>,
}

/// Parse a sysfs cache `size` (`32K`, `1024K`, `16M`, `512`) to bytes.
pub fn parse_cache_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let (digits, multiplier) = match text.chars().last()? {
        'K' | 'k' => (&text[..text.len() - 1], 1024),
        'M' | 'm' => (&text[..text.len() - 1], 1024 * 1024),
        'G' | 'g' => (&text[..text.len() - 1], 1024 * 1024 * 1024),
        _ => (text, 1),
    };
    digits.trim().parse::<u64>().ok()?.checked_mul(multiplier)
}

/// Sum each cache instance once (instances are identified by level, type and the CPUs that
/// share them). L1 adds data and instruction caches.
pub fn cache_totals(entries: &[CacheEntry]) -> CacheTotals {
    let mut seen = HashMap::new();
    let mut sums = CacheSums::new();
    for entry in entries {
        let kind = entry.kind.trim();
        let shared = entry.shared_cpu_list.trim();
        if shared.is_empty() || !matches!(kind, "Data" | "Instruction" | "Unified") {
            sums.invalidate(entry.level);
            continue;
        }
        match seen.insert((entry.level, kind, shared), entry.size) {
            None => sums.add(entry.level, entry.size),
            Some(old) if old != entry.size => sums.invalidate(entry.level),
            _ => {}
        }
    }
    sums.finish()
}

/// Zero is the initial sum. None permanently invalidates that level, even
/// if more instances follow the missing or inconsistent one.
pub(super) struct CacheSums([Option<u64>; 3]);

impl CacheSums {
    pub(super) fn new() -> Self {
        Self([Some(0); 3])
    }

    pub(super) fn add(&mut self, level: u8, size: u64) {
        if (1..=3).contains(&level) {
            let sum = &mut self.0[usize::from(level - 1)];
            *sum = sum.filter(|_| size > 0).and_then(|n| n.checked_add(size));
        }
    }

    pub(super) fn invalidate(&mut self, level: u8) {
        self.add(level, 0);
    }

    pub(super) fn finish(self) -> CacheTotals {
        let [l1, l2, l3] = self.0.map(|n| n.filter(|&size| size > 0));
        CacheTotals { l1, l2, l3 }
    }
}

/// Parse `/sys/class/net/<if>/speed` (megabits per second) to bits per second. The kernel
/// reports `-1` (or fails the read) when the link is down or the driver cannot tell.
pub fn parse_link_speed_bps(text: &str) -> Option<u64> {
    let mbps: i64 = text.trim().parse().ok()?;
    (mbps > 0).then(|| mbps as u64 * 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: u8, kind: &str, size: u64, shared: &str) -> CacheEntry {
        CacheEntry {
            level,
            kind: kind.into(),
            size,
            shared_cpu_list: shared.into(),
        }
    }

    #[test]
    fn sizes_parse_with_units() {
        assert_eq!(parse_cache_size("32K\n"), Some(32 * 1024));
        assert_eq!(parse_cache_size("16M"), Some(16 * 1024 * 1024));
        assert_eq!(parse_cache_size("1G"), Some(1 << 30));
        assert_eq!(parse_cache_size("512"), Some(512));
        assert_eq!(parse_cache_size("K"), None);
        assert_eq!(parse_cache_size(""), None);
        assert_eq!(parse_cache_size("lots"), None);
    }

    #[test]
    fn inconsistent_or_incomplete_instances_invalidate_only_their_level() {
        for bad in [
            entry(2, "Unified", 2048, "0-3"),
            entry(2, "Unified", 0, "4-7"),
            entry(2, "", 1024, "4-7"),
            entry(2, "Unified", 1024, ""),
            entry(2, "Unified", u64::MAX, "4-7"),
        ] {
            let totals = cache_totals(&[
                entry(2, "Unified", 1024, "0-3"),
                bad,
                entry(2, "Unified", 1024, "8-11"),
                entry(3, "Unified", 65536, "0-11"),
            ]);
            assert_eq!(totals.l2, None);
            assert_eq!(totals.l3, Some(65536));
        }
    }

    #[test]
    fn shared_caches_count_once() {
        // Two cores with SMT siblings (0,2) and (1,3): private L1d/L1i/L2, one shared L3.
        let mut entries = Vec::new();
        for cpu in 0..4 {
            let core = if cpu % 2 == 0 { "0,2" } else { "1,3" };
            entries.push(entry(1, "Data", 48 * 1024, core));
            entries.push(entry(1, "Instruction", 32 * 1024, core));
            entries.push(entry(2, "Unified", 1280 * 1024, core));
            entries.push(entry(3, "Unified", 24 << 20, "0-3"));
        }
        let totals = cache_totals(&entries);
        assert_eq!(totals.l1, Some(2 * (48 + 32) * 1024));
        assert_eq!(totals.l2, Some(2 * 1280 * 1024));
        assert_eq!(totals.l3, Some(24 << 20));
        assert_eq!(cache_totals(&[]), CacheTotals::default());
    }

    #[test]
    fn link_speed_is_megabits_or_unknown() {
        assert_eq!(parse_link_speed_bps("1000\n"), Some(1_000_000_000));
        assert_eq!(parse_link_speed_bps("-1\n"), None);
        assert_eq!(parse_link_speed_bps("0"), None);
        assert_eq!(parse_link_speed_bps(""), None);
    }
}

/// DRM busy time is an integer percentage. Some drivers report sentinel
/// values on error. Treat those as gaps, including on an otherwise idle GPU.
pub fn gpu_busy(text: &str) -> Option<f32> {
    text.trim()
        .parse::<u8>()
        .ok()
        .filter(|v| *v <= 100)
        .map(f32::from)
}

/// Only DRM card entries represent adapters. Reject connectors and render nodes.
pub fn card_index(name: &str) -> Option<u32> {
    let n = name.strip_prefix("card")?;
    n.bytes()
        .all(|v| v.is_ascii_digit())
        .then(|| n.parse().ok())
        .flatten()
}

#[test]
fn drm_counters_and_devices() {
    assert_eq!(card_index("card12"), Some(12));
    for invalid in ["card", "card0-DP-1", "renderD128", "card-1", "card+1"] {
        assert_eq!(card_index(invalid), None);
    }
    assert_eq!(gpu_busy("0\n"), Some(0.));
    assert_eq!(gpu_busy(" 100 "), Some(100.));
    for bad in ["-1", "101", "4294967295", "busy", ""] {
        assert_eq!(gpu_busy(bad), None);
    }
}
