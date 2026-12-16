//! Linux reads addresses only during discovery. Sampling needs just the
//! counters in /proc/net/dev, even when interfaces appear between refreshes.
use std::{collections::BTreeMap, fs, path::Path};
use taskmanager_core::{
    platform::parse::net::{interface_counters, net_kind_from_name, InterfaceCounters},
    telemetry::NetInfo,
    Reading,
};

const ROOT: &str = "/sys/class/net";

fn interface(name: &str) -> NetInfo {
    NetInfo {
        id: name.into(),
        name: name.into(),
        kind: net_kind_from_name(name),
        ..Default::default()
    }
}

pub(crate) fn inventory() -> Vec<NetInfo> {
    let mut interfaces = BTreeMap::new();
    // Keep interfaces with no configured IP, including those on systems
    // where the interface address query is restricted.
    for entry in fs::read_dir(ROOT).into_iter().flatten().flatten() {
        if let Ok(name) = entry.file_name().into_string() {
            interfaces.insert(name.clone(), interface(&name));
        }
    }
    // nix reads each address using the layout for its actual family.
    for entry in nix::ifaddrs::getifaddrs().into_iter().flatten() {
        let name = entry.interface_name;
        let net = interfaces
            .entry(name.clone())
            .or_insert_with(|| interface(&name));
        let Some(addr) = entry.address else { continue };
        if let Some(v4) = addr.as_sockaddr_in() {
            net.ipv4.push(v4.ip().to_string());
        } else if let Some(v6) = addr.as_sockaddr_in6() {
            net.ipv6.push(v6.ip().to_string());
        } else if let Some(link) = addr.as_link_addr().filter(|link| link.halen() == 6) {
            if let Some(mac) = link.addr().filter(|mac| *mac != [0; 6]) {
                net.mac = Reading::Value(mac.map(|n| format!("{n:02x}")).join(":"));
            }
        }
    }
    interfaces
        .into_values()
        .map(|mut net| {
            for ips in [&mut net.ipv4, &mut net.ipv6] {
                ips.sort();
                ips.dedup();
            }
            net
        })
        .collect()
}

pub(crate) enum Counters {
    Full(InterfaceCounters),
    Bytes([Option<u64>; 2]),
}

pub(crate) fn counters() -> BTreeMap<String, Counters> {
    if let Ok(text) = fs::read_to_string("/proc/net/dev") {
        return text
            .lines()
            .filter_map(interface_counters)
            .map(|(id, counts)| (id.to_owned(), Counters::Full(counts)))
            .collect();
    }
    sysfs(Path::new(ROOT))
}

fn sysfs(root: &Path) -> BTreeMap<String, Counters> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let dir = entry.path().join("statistics");
        let pair = |metric: &str| {
            ["rx", "tx"].map(|direction| {
                fs::read_to_string(dir.join(format!("{direction}_{metric}")))
                    .ok()?
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
        };
        let bytes = pair("bytes");
        let counts = match (bytes, pair("packets"), pair("errors")) {
            (
                [Some(rx), Some(tx)],
                [Some(rx_packets), Some(tx_packets)],
                [Some(rx_errors), Some(tx_errors)],
            ) => Counters::Full(InterfaceCounters {
                bytes: [rx, tx],
                packets: [rx_packets, tx_packets],
                errors: [rx_errors, tx_errors],
                drops: pair("dropped"),
                multicast: [
                    fs::read_to_string(dir.join("multicast"))
                        .ok()
                        .and_then(|s| s.trim().parse().ok()),
                    None,
                ],
            }),
            _ => Counters::Bytes(bytes),
        };
        all.insert(name, counts);
    }
    all
}

#[cfg(test)]
#[path = "network_test.rs"]
mod tests;
