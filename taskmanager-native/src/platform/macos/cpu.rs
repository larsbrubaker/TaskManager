//! Package and hypervisor facts have different availability on guests.
use super::sysctl_u64;
use taskmanager_core::telemetry::CpuInfo;

pub(super) fn inventory(cpu: &mut CpuInfo) {
    cpu.sockets = sysctl_u64("hw.packages")
        .filter(|&n| n > 0)
        .and_then(|n| usize::try_from(n).ok())
        .into();
    cpu.virtualization = sysctl_u64("kern.hv_support")
        .filter(|&n| n <= 1)
        .map(|n| {
            if n == 1 {
                CpuInfo::APPLE_HV_SUPPORTED
            } else {
                CpuInfo::APPLE_HV_UNSUPPORTED
            }
            .to_owned()
        })
        .into();
    cpu.is_vm = sysctl_u64("kern.hv_vmm_present")
        .filter(|&n| n <= 1)
        .map(|n| n == 1)
        .into();
}

#[cfg(test)]
mod tests {
    use super::super::*;
    #[test]
    fn mac_cpu_inventory_matches_package_and_hypervisor_sysctls() {
        let mut info = MachineInfo::default();
        machine_extras(&mut info);
        if let Some(n) = sysctl_u64("hw.packages").filter(|&n| n > 0) {
            assert_eq!(info.cpu.sockets, Reading::Value(n as usize));
        }
        if let Some(n @ 0..=1) = sysctl_u64("kern.hv_support") {
            assert_eq!(
                info.cpu.virtualization.value().map(String::as_str),
                Some(if n == 1 {
                    "Apple Hypervisor supported"
                } else {
                    "Apple Hypervisor unsupported"
                })
            );
        }
    }
}
