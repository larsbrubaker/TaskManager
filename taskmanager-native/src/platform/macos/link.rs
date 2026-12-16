//! Darwin's interface MIB provides the line rate at inventory refresh
//! and a consistent snapshot of byte, packet and error totals each tick.
use std::mem::size_of;
use taskmanager_core::platform::parse::net::InterfaceCounters;

fn read(device: &str) -> Option<libc::ifmibdata> {
    read_index(nix::net::if_::if_nametoindex(device).ok()?)
}

fn read_index(index: u32) -> Option<libc::ifmibdata> {
    if index == 0 {
        return None;
    }
    let mut mib = [
        libc::CTL_NET,
        libc::PF_LINK,
        libc::NETLINK_GENERIC,
        libc::IFMIB_IFDATA,
        i32::try_from(index).ok()?,
        libc::IFDATA_GENERAL,
    ];
    let mut len = size_of::<libc::ifmibdata>();
    // SAFETY: ifmibdata contains only integer fields and arrays, all valid at zero.
    let mut data: libc::ifmibdata = unsafe { std::mem::zeroed() };
    // SAFETY: mib has six integers, data is writable for len bytes and the
    // null new-value pointer requests a read-only operation.
    let status = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as _,
            (&raw mut data).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || len != size_of::<libc::ifmibdata>() {
        return None;
    }
    Some(data)
}

// An interface index may have been reused since the name lookup.
fn matches_name(device: &str, data: &libc::ifmibdata) -> bool {
    let name = data.ifmd_name.map(|byte| byte as u8);
    name.iter()
        .position(|b| *b == 0)
        .is_some_and(|end| &name[..end] == device.as_bytes())
}

/// Look up names and indices together. This avoids fetching addresses,
/// routes and other inventory data every time the graphs advance.
pub(crate) fn live_counters() -> Option<Vec<(String, Option<InterfaceCounters>)>> {
    let interfaces = nix::net::if_::if_nameindex().ok()?;
    interfaces
        .iter()
        .map(|interface| {
            let name = interface.name().to_str().ok()?;
            let values = read_index(interface.index()).and_then(|data| from_mib(name, &data));
            Some((name.to_owned(), values))
        })
        .collect()
}

pub(crate) fn counters(device: &str) -> Option<InterfaceCounters> {
    from_mib(device, &read(device)?)
}

fn from_mib(device: &str, data: &libc::ifmibdata) -> Option<InterfaceCounters> {
    if !matches_name(device, data) {
        return None;
    }
    let d = data.ifmd_data;
    Some(InterfaceCounters {
        bytes: [d.ifi_ibytes, d.ifi_obytes],
        packets: [d.ifi_ipackets, d.ifi_opackets],
        errors: [d.ifi_ierrors, d.ifi_oerrors],
        multicast: [Some(d.ifi_imcasts), Some(d.ifi_omcasts)],
        drops: [Some(d.ifi_iqdrops), Some(u64::from(data.ifmd_snd_drops))],
    })
}

pub(super) fn speed(device: &str) -> Option<u64> {
    checked_speed(device, &read(device)?)
}

fn checked_speed(device: &str, data: &libc::ifmibdata) -> Option<u64> {
    let active = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
    let rate = data.ifmd_data.ifi_baudrate;
    (matches_name(device, data)
        && data.ifmd_flags & active == active
        && !matches!(rate, 0 | u64::MAX))
    .then_some(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_use_the_input_and_send_queue_fields() {
        // SAFETY: zero is valid for every field of this integer record.
        let mut data: libc::ifmibdata = unsafe { std::mem::zeroed() };
        data.ifmd_name[..3].copy_from_slice(&(*b"en0").map(|b| b as libc::c_char));
        data.ifmd_data.ifi_imcasts = 1 << 36;
        data.ifmd_data.ifi_omcasts = 3;
        data.ifmd_data.ifi_iqdrops = 1 << 34;
        data.ifmd_snd_drops = 17;
        data.ifmd_data.ifi_ierrors = 1;
        data.ifmd_data.ifi_oerrors = 2;
        assert!(from_mib("en1", &data).is_none());
        let values = from_mib("en0", &data).unwrap();
        assert_eq!(values.multicast, [Some(1 << 36), Some(3)]);
        assert_eq!(values.drops, [Some(1 << 34), Some(17)]);
        assert_eq!(values.errors, [1, 2]);
    }

    #[test]
    fn line_rate_requires_a_matching_active_interface() {
        // SAFETY: zero is valid for every field of this integer record.
        let mut data: libc::ifmibdata = unsafe { std::mem::zeroed() };
        data.ifmd_name[..3].copy_from_slice(&(*b"en0").map(|b| b as libc::c_char));
        data.ifmd_flags = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
        data.ifmd_data.ifi_baudrate = 10_000_000_000;
        assert_eq!(checked_speed("en0", &data), Some(10_000_000_000));
        assert_eq!(checked_speed("en1", &data), None);
        for flag in [libc::IFF_UP, libc::IFF_RUNNING] {
            data.ifmd_flags ^= flag as u32;
            assert_eq!(checked_speed("en0", &data), None);
            data.ifmd_flags ^= flag as u32;
        }
        for invalid in [0, u64::MAX] {
            data.ifmd_data.ifi_baudrate = invalid;
            assert_eq!(checked_speed("en0", &data), None);
        }
    }
}
