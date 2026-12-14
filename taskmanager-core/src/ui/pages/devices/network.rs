//! Interface identity and cumulative totals below the two transfer plots.
use super::{count, display, size, Device};
use crate::{
    format::format_count,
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
    if !n.ipv4.is_empty() {
        d.stat("IPv4", n.ipv4.join(", "));
    }
    if !n.ipv6.is_empty() {
        d.stat("IPv6", n.ipv6.join(", "));
    }
}
