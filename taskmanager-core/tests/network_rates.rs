//! Network diagnostics use capture time and independent per-interface integer deltas.
use agg_gui::clock;
use std::time::Duration;
use taskmanager_core::{
    telemetry::{NetSample, PacketSample},
    HistoryStore,
    Reading::*,
    SeriesId::*,
    Snapshot,
};

#[test]
fn network_rates_require_adjacent_counters_and_elapsed_time() {
    let _time = clock::scoped_virtual(None);
    let mut store = HistoryStore::new(12);
    let nic = |id: &str, count| NetSample {
        id: id.into(),
        packets: Some(PacketSample {
            errors: [Value(count), Unavailable],
            multicast: Some([Value(count), Unavailable]),
            drops: [Value(5), Value(u64::MAX - count)],
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut push = |ms, networks| {
        clock::advance(Duration::from_millis(ms));
        let mut s = Snapshot::new(clock::now());
        s.networks = networks;
        store.record(&s);
    };
    let big = 1u64 << 58;
    push(0, vec![nic("b", 0), nic("a", big)]);
    push(500, vec![nic("a", big + 3), nic("b", 1)]);
    push(2000, vec![nic("a", big + 4)]);
    push(500, vec![nic("a", 1), nic("b", 3)]);
    push(0, vec![nic("a", 2)]);
    push(500, vec![]);
    push(500, vec![nic("a", 3)]);
    push(500, vec![nic("a", 4)]);
    let values = |key| store.get(&key).unwrap().iter().collect::<Vec<_>>();
    assert_eq!(
        values(NetRxErrors("a".into())),
        [
            Unavailable,
            Value(6.),
            Value(0.5),
            Unavailable,
            Unavailable,
            Unavailable,
            Unavailable,
            Value(2.)
        ]
    );
    assert_eq!(
        values(NetRxMulticast("a".into())),
        values(NetRxErrors("a".into()))
    );
    assert_eq!(values(NetTxMulticast("a".into())), [Unavailable; 8]);
    assert_eq!(values(NetTxErrors("a".into())), [Unavailable; 8]);
    assert_eq!(
        values(NetRxErrors("b".into()))[1..4],
        [Value(2.), Unavailable, Unavailable]
    );
    assert_eq!(values(NetRxDrops("a".into()))[3], Value(0.));
    assert_eq!(
        values(NetTxDrops("a".into()))[3],
        Value((big + 3) as f32 * 2.)
    );
}
