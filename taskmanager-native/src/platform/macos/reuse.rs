//! Check Mach page activity against an independent system reader.
use super::*;
use std::process::Command;

#[test]
fn mach_reactivation_purge_and_zero_fill_deltas_agree_with_vm_stat() {
    // Bound each native sample with two independent readings. The counters
    // are system-wide and can move while either process is running.
    fn totals() -> [u64; 4] {
        let out = Command::new("/usr/bin/vm_stat").output().unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        [
            "Pages reactivated:",
            "Pages purged:",
            "Pages zero filled:",
            "\"Translation faults\":",
        ]
        .map(|name| {
            text.lines()
                .find_map(|line| line.strip_prefix(name))
                .unwrap()
                .trim()
                .trim_end_matches('.')
                .parse()
                .unwrap()
        })
    }
    let mut memory = MemoryExtras::new();
    let sample = |memory: &mut MemoryExtras| {
        let mut ram = MemorySample::default();
        memory.fill(&mut ram).unwrap();
        let [reactivated, purged] = ram.page_reuse.unwrap();
        let Some(taskmanager_core::telemetry::PageFaults::CopyOnWrite([faults, _])) =
            ram.page_faults
        else {
            panic!("missing faults")
        };
        [reactivated, purged, ram.zero_filled.unwrap(), faults]
    };
    assert_eq!(sample(&mut memory), [Reading::Unavailable; 4]);
    // Start from zero so accumulating the production deltas reconstructs
    // each absolute reading, even when no pages are purged during the test.
    memory.reuse.sample([Some(0); 2]);
    memory.faults.sample([Some(0); 2]);
    memory.zero_filled = Some(0);
    let mut current = [0u64; 4];
    use taskmanager_core::telemetry::{DEFAULT_SAMPLE_INTERVAL, MIN_SAMPLE_INTERVAL};
    for interval in [DEFAULT_SAMPLE_INTERVAL, MIN_SAMPLE_INTERVAL] {
        // XNU's rate_limit_host_statistics shares a cache across tasks. A
        // concurrent sampler can leave us with an older reply than vm_stat.
        // Detect that independently of the page counters under test.
        // Require two consecutive fresh endpoints, never widen the bounds.
        let mut consecutive = 0;
        for _ in 0..12 {
            std::thread::sleep(interval);
            let low = totals();
            let delta = sample(&mut memory).map(|n| n.into_value().unwrap());
            let high = totals();
            for i in 0..4 {
                current[i] = current[i].checked_add(delta[i]).unwrap();
                assert!(
                    current[i] <= high[i],
                    "counter {i} exceeds vm_stat: {current:?} > {high:?}"
                );
            }
            if current[3] < low[3] {
                consecutive = 0;
                continue;
            }
            for i in 0..3 {
                assert!(
                    (low[i]..=high[i]).contains(&current[i]),
                    "VM counter {i} at {interval:?}: {current:?} outside {low:?}..={high:?}"
                );
            }
            consecutive += 1;
            if consecutive == 2 {
                eprintln!(
                    "At {interval:?} reactivated, purged, zero-filled and fault deltas: {delta:?}"
                );
                break;
            }
        }
        assert_eq!(consecutive, 2, "no fresh VM pair at {interval:?}");
    }
}

#[test]
fn ram_and_composition_come_from_the_same_vm_reply() {
    let mut memory = MemoryExtras::new();
    let mut ram = MemorySample {
        total: Reading::Value(u64::MAX),
        ..Default::default()
    };
    memory.fill(&mut ram).unwrap();
    assert_eq!(
        ram.used,
        Reading::Value(
            ram.app.into_value().unwrap()
                + ram.wired.into_value().unwrap()
                + ram.compressed.into_value().unwrap()
        )
    );
    assert!(ram.available.is_value());
    // App memory excludes purgeable pages, while cache includes them.
    // The two independent classifications must account for the same bytes.
    let backing = ram.backing.unwrap();
    let anonymous = backing.anonymous.into_value().unwrap();
    let file = backing.file_backed.into_value().unwrap();
    let purgeable = ram.purgeable.unwrap().into_value().unwrap();
    assert_eq!(ram.cached, Reading::Value(file + purgeable));
    let page = memory.page_size.unwrap();
    eprintln!("Purgeable pages {}", purgeable / page);
    assert_eq!(purgeable % page, 0);
    assert_eq!(anonymous % page, 0);
    assert_eq!(file % page, 0);
    assert_eq!(
        anonymous
            .checked_sub(ram.app.into_value().unwrap())
            .unwrap(),
        ram.cached.into_value().unwrap().checked_sub(file).unwrap()
    );
    eprintln!(
        "Anonymous pages {}, file-backed pages {}, page size {page}",
        anonymous / page,
        file / page
    );
}

#[test]
fn free_and_speculative_bytes_match_mach() {
    let mut memory = MemoryExtras::new();
    let page = sysctl_u64("hw.pagesize").unwrap();
    let counts = |memory: &MemoryExtras| {
        let stats = vm_statistics(memory.host.port()).unwrap();
        [stats.free_count, stats.speculative_count].map(u64::from)
    };
    for _ in 0..30 {
        let before = counts(&memory);
        let mut ram = MemorySample::default();
        memory.fill(&mut ram).unwrap();
        let after = counts(&memory);
        if before == after {
            let [inclusive, speculative] = before;
            let pool = ram.free_pages.unwrap();
            eprintln!("Mach counts {before:?}, page size {page}, {pool:?}");
            assert_eq!(pool.speculative, Reading::Value(speculative * page));
            assert_eq!(pool.free, Reading::Value((inclusive - speculative) * page));
            return;
        }
    }
    panic!("no stable Mach free count");
}
