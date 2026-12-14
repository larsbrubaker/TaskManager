//! Compute package capacity from the cache instances in every CPU class.
use taskmanager_core::telemetry::{CacheGroup, CpuInfo};

pub(super) fn inventory(
    cpu: &mut CpuInfo,
    number: impl Fn(&str) -> Option<u64>,
    text: impl Fn(&str) -> Option<String>,
) {
    let read = |name: &str| number(name).filter(|&v| v > 0);
    cpu.l1_groups.clear();
    cpu.l2_groups.clear();
    cpu.l3 = read("hw.l3cachesize")
        .and_then(|s| s.checked_mul(read("hw.packages")?))
        .into();
    let Some(levels) = read("hw.nperflevels") else {
        // An Apple silicon guest may lack class information. A single
        // global cache size is not evidence that all cores are alike.
        let cores = read("hw.physicalcpu").filter(|_| cfg!(target_arch = "x86_64"));
        cpu.l1 = cores
            .and_then(|n| {
                read("hw.l1dcachesize")?
                    .checked_add(read("hw.l1icachesize")?)?
                    .checked_mul(n)
            })
            .into();
        cpu.l2 = cores
            .and_then(|n| read("hw.l2cachesize")?.checked_mul(n))
            .into();
        return;
    };
    // Validate each level independently. One absent field should neither
    // understate the package total nor hide a different, complete level.
    let mut physical = Some(0u64);
    let mut logical = Some(0u64);
    for i in 0..levels {
        let prefix = format!("hw.perflevel{i}");
        let field = |name: &str| read(&format!("{prefix}.{name}"));
        let name = text(&format!("{prefix}.name")).unwrap_or_else(|| format!("Level {i}"));
        let cores = field("physicalcpu");
        let threads = field("logicalcpu");
        physical = physical.and_then(|n| n.checked_add(cores?));
        logical = logical.and_then(|n| n.checked_add(threads?));
        let l1 = field("l1dcachesize").and_then(|d| d.checked_add(field("l1icachesize")?));
        if let (Some(n), Some(size)) = (cores, l1) {
            cpu.l1_groups.push(CacheGroup::new(&name, n, size));
        }
        if let (Some(n), Some(per), Some(size)) =
            (threads, field("cpusperl2"), field("l2cachesize"))
        {
            cpu.l2_groups
                .push(CacheGroup::new(name, n.div_ceil(per), size));
        }
    }
    if physical != read("hw.physicalcpu") || cpu.l1_groups.len() as u64 != levels {
        cpu.l1_groups.clear();
    }
    if logical != read("hw.logicalcpu") || cpu.l2_groups.len() as u64 != levels {
        cpu.l2_groups.clear();
    }
    cpu.l1 = CacheGroup::total(&cpu.l1_groups);
    cpu.l2 = CacheGroup::total(&cpu.l2_groups);
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::Reading;

    fn cache_totals(
        read: impl Fn(&str) -> Option<u64>,
    ) -> (Reading<u64>, Reading<u64>, Reading<u64>) {
        let mut cpu = CpuInfo::default();
        inventory(&mut cpu, read, |_| None);
        (cpu.l1, cpu.l2, cpu.l3)
    }
    fn fixture(key: &str) -> Option<u64> {
        Some(match key {
            "hw.nperflevels" => 2,
            "hw.physicalcpu" | "hw.logicalcpu" => 10,
            "hw.perflevel0.physicalcpu" | "hw.perflevel0.logicalcpu" => 4,
            "hw.perflevel1.physicalcpu" | "hw.perflevel1.logicalcpu" => 6,
            "hw.perflevel0.cpusperl2" => 4,
            "hw.perflevel1.cpusperl2" => 3,
            _ if key.ends_with(".l1dcachesize") => 64 << 10,
            _ if key.ends_with(".l1icachesize") => 128 << 10,
            _ if key.ends_with(".l2cachesize") => 6 << 20,
            _ => return None,
        })
    }

    #[test]
    fn incomplete_class_never_becomes_a_package_total() {
        let missing = |field| cache_totals(|k| if k == field { None } else { fixture(k) });
        let l1 = Reading::Value(1920 << 10);
        let l2 = Reading::Value(18 << 20);
        assert_eq!(cache_totals(fixture), (l1, l2, Reading::Unavailable));
        assert_eq!(
            missing("hw.perflevel1.l1icachesize"),
            (Reading::Unavailable, l2, Reading::Unavailable)
        );
        assert_eq!(
            missing("hw.perflevel0.cpusperl2"),
            (l1, Reading::Unavailable, Reading::Unavailable)
        );
    }
}
