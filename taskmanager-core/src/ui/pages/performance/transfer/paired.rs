//! Directional plots used by Performance and the live Settings preview.
use super::*;

/// Compare both directions on the same scale, including while it animates.
/// Never substitute an idle direction's missing latency with a zero.
pub(in crate::ui::pages) enum Pair<'a> {
    Latency(&'a str),
    Requests(&'a str),
    Packets(&'a str),
    DiskErrors(&'a str),
    Retries(&'a str),
    Errors(&'a str),
    Drops(&'a str),
    Multicast(&'a str),
}

pub(in crate::ui::pages) fn paired(
    data: &TelemetryState,
    f: &Fonts,
    style: Settings,
    pair: Pair<'_>,
    cursor: &LinkedCursor,
) -> Vec<DevicePlot> {
    let format: fn(Reading<f32>) -> String = match pair {
        Pair::Latency(_) => latency,
        Pair::Requests(_) => request_size,
        Pair::Packets(_) => packet_size,
        Pair::Errors(_)
        | Pair::Drops(_)
        | Pair::Multicast(_)
        | Pair::DiskErrors(_)
        | Pair::Retries(_) => |v| display(v, |n| format!("{n:.1}")),
    };
    let (ids, channel, captions) = match pair {
        Pair::Latency(id) => (
            [
                Id::DiskReadLatency(id.into()),
                Id::DiskWriteLatency(id.into()),
            ],
            Channel::Disk,
            [
                ("Read latency", "disk-read-latency-plot"),
                ("Write latency", "disk-write-latency-plot"),
            ],
        ),
        Pair::Requests(id) => (
            [Id::DiskReadSize(id.into()), Id::DiskWriteSize(id.into())],
            Channel::Disk,
            [
                ("Avg read size", "disk-read-size-plot"),
                ("Avg write size", "disk-write-size-plot"),
            ],
        ),
        Pair::DiskErrors(id) => (
            [
                Id::DiskReadErrors(id.into()),
                Id::DiskWriteErrors(id.into()),
            ],
            Channel::Disk,
            [
                ("Read errors/s", "disk-read-errors-plot"),
                ("Write errors/s", "disk-write-errors-plot"),
            ],
        ),
        Pair::Retries(id) => (
            [
                Id::DiskReadRetries(id.into()),
                Id::DiskWriteRetries(id.into()),
            ],
            Channel::Disk,
            [
                ("Read retries/s", "disk-read-retries-plot"),
                ("Write retries/s", "disk-write-retries-plot"),
            ],
        ),
        Pair::Errors(id) => (
            [Id::NetRxErrors(id.into()), Id::NetTxErrors(id.into())],
            Channel::Network,
            [
                ("Receive errors/s", "rx-errors-plot"),
                ("Send errors/s", "tx-errors-plot"),
            ],
        ),
        Pair::Multicast(id) => (
            [Id::NetRxMulticast(id.into()), Id::NetTxMulticast(id.into())],
            Channel::Network,
            [
                ("Multicast in/s", "rx-multicast-plot"),
                ("Multicast out/s", "tx-multicast-plot"),
            ],
        ),
        Pair::Drops(id) => (
            [Id::NetRxDrops(id.into()), Id::NetTxDrops(id.into())],
            Channel::Network,
            [
                ("Receive drops/s", "rx-drops-plot"),
                ("Send drops/s", "tx-drops-plot"),
            ],
        ),
        Pair::Packets(id) => (
            [Id::NetRxSize(id.into()), Id::NetTxSize(id.into())],
            Channel::Network,
            [
                ("Avg packet in", "packet-in-size-plot"),
                ("Avg packet out", "packet-out-size-plot"),
            ],
        ),
    };
    let [Some(read), Some(write)] = ids.each_ref().map(|key| data.history().get(key)) else {
        return Vec::new();
    };
    if ![read, write]
        .iter()
        .any(|h| h.values().rev().any(f32::is_finite))
    {
        return Vec::new();
    }
    let latency = matches!(pair, Pair::Latency(_));
    let rates = matches!(
        pair,
        Pair::Errors(_)
            | Pair::Drops(_)
            | Pair::Multicast(_)
            | Pair::DiskErrors(_)
            | Pair::Retries(_)
    );
    let (old, new) = pair_scale([read, write], style, latency || rates);
    [read, write]
        .into_iter()
        .zip([channel, Channel::Thermals])
        .zip(captions)
        .enumerate()
        .map(|(i, ((h, channel), (title, name)))| {
            let graph = TraceGraph::new(channel)
                .styled(style)
                .sampled(data.sampled_at);
            let graph = if latency {
                graph.response_axes(f, old, new)
            } else if rates {
                graph.event_rate_axes(f, old, new)
            } else {
                graph.byte_axes(f, old, new)
            };
            DevicePlot {
                title,
                name,
                channel,
                reading: format(h.latest().unwrap_or_default()),
                graph: graph
                    .with_scale(channel, Some(h), old, new)
                    .inspect(f, &data.timeline, Some(h))
                    .link_cursor(cursor, 5 + i, Some(Box::new(format)), None),
            }
        })
        .collect()
}
