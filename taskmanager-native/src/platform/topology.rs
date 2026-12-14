//! Static CPU topology. Keep the same index order as sysinfo's per-CPU samples.
//! Never substitute a socket number for a missing NUMA node.
use taskmanager_core::telemetry::CpuInfo;

#[cfg(any(target_os = "linux", test))]
pub(super) fn linux<'a>(
    cpu: &mut CpuInfo,
    root: &std::path::Path,
    names: impl Iterator<Item = &'a str>,
) {
    use std::{collections::BTreeSet, fs};
    let mut packages = BTreeSet::new();
    let mut base = BTreeSet::new();
    let mut nodes = Vec::new();
    let mut ids = BTreeSet::new();
    for name in names {
        let Some(id) = name.strip_prefix("cpu").and_then(|s| s.parse::<u32>().ok()) else {
            return;
        };
        if !ids.insert(id) {
            return;
        }
        let dir = root.join(format!("cpu{id}"));
        let number = |path: &str| {
            fs::read_to_string(dir.join(path))
                .ok()?
                .trim()
                .parse::<u32>()
                .ok()
        };
        packages.insert(number("topology/physical_package_id"));
        base.insert(number("cpufreq/base_frequency").filter(|&v| v > 0));
        let node = || {
            let mut result = None;
            for entry in fs::read_dir(&dir).ok()? {
                let name = entry.ok()?.file_name();
                if let Some(n) = name.to_str()?.strip_prefix("node") {
                    if result.is_some() {
                        return None;
                    }
                    result = Some(n.parse::<u32>().ok()?);
                }
            }
            result
        };
        nodes.push(node());
    }
    if ids.is_empty() || ids.len() != cpu.logical_cores {
        return;
    }
    // A cpufreq policy can be shared by several CPUs. Present the distinct
    // values in stable order. Missing attributes only invalidate their field.
    let policy = |file: &str| {
        let values = ids
            .iter()
            .map(|id| {
                let raw = fs::read_to_string(root.join(format!("cpu{id}/cpufreq/{file}"))).ok()?;
                let value = raw.trim();
                (!value.is_empty() && !value.chars().any(char::is_control))
                    .then(|| value.to_owned())
            })
            .collect::<Option<BTreeSet<_>>>()?;
        Some(values.into_iter().collect::<Vec<_>>().join(", "))
    };
    cpu.frequency_driver = policy("scaling_driver").into();
    cpu.governor = policy("scaling_governor").into();
    cpu.power_preference = policy("energy_performance_preference").into();
    cpu.numa_nodes = nodes.into_iter().collect::<Option<_>>().unwrap_or_default();
    if !packages.contains(&None) {
        cpu.sockets = Some(packages.len()).into();
    }
    // A hybrid processor can report distinct base clocks. A single value
    // is meaningful only when all logical processors agree.
    if base.len() == 1 {
        cpu.base_mhz = base
            .pop_first()
            .flatten()
            .map(|khz| khz as f32 / 1000.)
            .into();
    }
}

#[cfg(windows)]
pub(super) fn windows_processor_count() -> Option<usize> {
    use windows_sys::Win32::System::Threading::{
        GetActiveProcessorCount, GetActiveProcessorGroupCount,
    };
    // sysinfo uses group-local Processor(n) counters. Group identity is
    // ambiguous on a host with multiple groups.
    // SAFETY: both calls take only scalar inputs. Group zero exists on Windows.
    let (groups, count) = unsafe { (GetActiveProcessorGroupCount(), GetActiveProcessorCount(0)) };
    (groups == 1 && (1..=64).contains(&count)).then_some(count as usize)
}

#[cfg(windows)]
pub(super) fn windows(cpu: &mut CpuInfo) {
    use windows_sys::Win32::System::Threading::GetNumaProcessorNode;
    let Some(count) = windows_processor_count() else {
        return;
    };
    if count != cpu.logical_cores {
        return;
    }
    let mut nodes = Vec::new();
    for i in 0..count {
        let mut node = u8::MAX;
        // SAFETY: i is a processor index in group zero, node points to a writable byte.
        if unsafe { GetNumaProcessorNode(i as u8, &mut node) } == 0 || node == u8::MAX {
            return;
        }
        nodes.push(u32::from(node));
    }
    cpu.numa_nodes = nodes;
}

/// Match the numbered Processor instances used by sysinfo for idle time.
/// PDH also returns an aggregate row and does not guarantee numeric order.
#[cfg(any(test, windows))]
pub(super) fn windows_kernel(count: usize, rows: Vec<(String, f64)>) -> Vec<Option<f32>> {
    if count > 64 {
        return Vec::new();
    }
    let mut values = vec![None; count];
    let mut seen = [false; 64];
    for (name, value) in rows {
        let Ok(index) = name.parse::<usize>() else {
            continue;
        };
        let Some(slot) = values.get_mut(index) else {
            continue;
        };
        *slot = (!seen[index] && (0.0..=100.0).contains(&value)).then_some(value as f32);
        seen[index] = true;
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use taskmanager_core::Reading;

    #[test]
    fn sysfs_topology_respects_sample_order_and_partial_information() {
        let tree = tempfile::tempdir().unwrap();
        let root = tree.path();
        for (id, package, node) in [(1, 4, 2), (5, 4, 2), (8, 7, 9)] {
            let dir = root.join(format!("cpu{id}"));
            fs::create_dir_all(dir.join("topology")).unwrap();
            fs::create_dir(dir.join("cpufreq")).unwrap();
            fs::write(dir.join("cpufreq/scaling_driver"), "intel_pstate\n").unwrap();
            fs::write(
                dir.join("cpufreq/scaling_governor"),
                if id == 8 { "performance" } else { "powersave" },
            )
            .unwrap();
            fs::write(
                dir.join("cpufreq/energy_performance_preference"),
                "balance_power\n",
            )
            .unwrap();
            fs::create_dir(dir.join(format!("node{node}"))).unwrap();
            fs::write(
                dir.join("topology/physical_package_id"),
                format!("{package}\n"),
            )
            .unwrap();
            fs::write(dir.join("cpufreq/base_frequency"), "2150000\n").unwrap();
        }
        let read = |names: [&str; 3]| {
            let mut cpu = CpuInfo {
                logical_cores: 3,
                ..Default::default()
            };
            linux(&mut cpu, root, names.into_iter());
            cpu
        };
        let order = ["cpu8", "cpu1", "cpu5"];
        let cpu = read(order);
        assert_eq!(cpu.numa_nodes, [9, 2, 2]);
        assert_eq!(cpu.sockets, Reading::Value(2));
        assert_eq!(cpu.base_mhz, Reading::Value(2150.));
        assert_eq!(cpu.frequency_driver.value().unwrap(), "intel_pstate");
        assert_eq!(cpu.governor.value().unwrap(), "performance, powersave");
        assert_eq!(cpu.power_preference.value().unwrap(), "balance_power");
        fs::write(root.join("cpu5/cpufreq/scaling_governor"), "   ").unwrap();
        fs::remove_file(root.join("cpu1/cpufreq/energy_performance_preference")).unwrap();
        fs::write(root.join("cpu5/cpufreq/base_frequency"), "1350000").unwrap();
        fs::write(root.join("cpu8/topology/physical_package_id"), "-1").unwrap();
        let mixed = read(order);
        assert!(mixed.base_mhz.is_unavailable() && mixed.sockets.is_unavailable());
        assert_eq!(mixed.numa_nodes, [9, 2, 2]);
        assert!(mixed.governor.is_unavailable() && mixed.power_preference.is_unavailable());
        assert_eq!(mixed.frequency_driver, cpu.frequency_driver);
        fs::create_dir(root.join("cpu1/node3")).unwrap();
        assert!(read(order).numa_nodes.is_empty());
        assert!(read(["cpu8", "cpu5", "cpu5"]).numa_nodes.is_empty());
        assert!(read(["cpu8", "cpu5", "cpu6"]).numa_nodes.is_empty());
    }
}

#[test]
fn windows_kernel_rows_follow_processor_numbers_and_reject_ambiguous_data() {
    let rows = [
        ("2", 7.5),
        ("0", 0.),
        ("_Total", 50.),
        ("5", f64::NAN),
        ("6", 120.),
        ("4", 7.),
        ("4", 8.),
        ("4", 9.),
        ("0,1", 15.),
        ("9999999", 8.),
        ("3", -2.),
    ]
    .map(|(name, value)| (name.to_string(), value));
    assert_eq!(
        windows_kernel(7, rows.to_vec()),
        vec![Some(0.), None, Some(7.5), None, None, None, None]
    );
    assert!(windows_kernel(65, rows.to_vec()).is_empty());
}
