//! Interface identity and cumulative totals below the two transfer plots.
use super::{count, display, mean_bytes, size, Device};
use crate::{
    format::{format_count, whole_bytes},
    telemetry::{NetInfo, NetKind, NetSample},
};

pub(super) fn stats(
    d: &mut Device,
    n: &NetInfo,
    net: Option<&NetSample>,
    data: &crate::TelemetryState,
) {
    d.stat("Interface", n.id.clone());
    let kind = match n.kind {
        NetKind::WiFi => "Wi-Fi",
        NetKind::Ethernet => "Ethernet",
        NetKind::Virtual => "Virtual",
        NetKind::Loopback => "Loopback",
        NetKind::Other => "Other",
    };
    d.stat("Connection type", kind.into());
    d.stat(
        "Received",
        size(net.map(|n| n.total_rx).unwrap_or_default()),
    );
    d.stat("Sent", size(net.map(|n| n.total_tx).unwrap_or_default()));

    // Keep direction pairs grouped even when an interface has no
    // IPv6 address. Missing samples retain their slots while history lasts.
    if data
        .history()
        .get(&crate::SeriesId::NetRxPackets(n.id.clone()))
        .is_some()
    {
        let packets = net.and_then(|n| n.packets).unwrap_or_default();
        let [rx, tx] = net.map(|s| [s.rx_bps, s.tx_bps]).unwrap_or_default();
        for ((name, rate), count) in [("Avg packet in", rx), ("Avg packet out", tx)]
            .into_iter()
            .zip(packets.per_second)
        {
            d.stat(name, display(mean_bytes(rate, count), whole_bytes));
        }
        if packets.multicast.is_some()
            || data
                .history()
                .get(&crate::SeriesId::NetRxMulticast(n.id.clone()))
                .is_some()
        {
            for (name, value) in ["Multicast in", "Multicast out"]
                .into_iter()
                .zip(packets.multicast.unwrap_or_default())
            {
                d.stat(name, display(value, format_count));
            }
        }
        for (values, labels) in [
            (packets.totals, ["Packets received", "Packets sent"]),
            (packets.errors, ["Receive errors", "Send errors"]),
            (packets.drops, ["Receive drops", "Send drops"]),
        ] {
            for (name, value) in labels.into_iter().zip(values) {
                d.stat(name, display(value, format_count));
            }
        }
    }
    d.stat("Hardware address", count(n.mac.as_ref()));
    if let Some(mtu) = n.mtu() {
        d.stat("MTU", whole_bytes(mtu.into()));
    }
    if !n.ipv4.is_empty() {
        d.stat("IPv4", n.ipv4.join(", "));
    }
    if !n.ipv6.is_empty() {
        d.stat("IPv6", n.ipv6.join(", "));
    }
}
