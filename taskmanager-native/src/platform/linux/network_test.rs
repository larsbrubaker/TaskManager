//! Repeated interface inventory and live loopback regression.
use super::super::super::*;
#[test]
fn linux_repeated_inventory_and_samples_keep_loopback() {
    let (mut provider, _) = native_platform();
    let mut previous = None;
    for _ in 0..32 {
        let info = provider.machine_info();
        let lo = info.networks.iter().find(|net| net.id == "lo").unwrap();
        assert!(lo.ipv4.iter().any(|addr| addr == "127.0.0.1"));
        assert!(!lo.mac.is_value());
        let snapshot = provider.sample(Instant::now());
        let net = snapshot.network("lo").unwrap();
        let packets = net.packets.as_ref().unwrap();
        if let Some(bytes) = previous {
            assert!(net.total_rx.into_value().unwrap() >= bytes);
            assert!(packets.per_second.iter().all(Reading::is_value));
        } else {
            assert!(packets.per_second.iter().all(Reading::is_unavailable));
        }
        previous = net.total_rx.into_value();
    }
}

#[test]
fn restricted_procfs_keeps_readable_sysfs_bytes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("eth0/statistics");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("rx_bytes"), "1234\n").unwrap();
    std::fs::write(dir.join("tx_bytes"), "5678\n").unwrap();
    let mut sampler = devices::DeviceSampler::default();
    let read = |sampler: &mut devices::DeviceSampler| {
        sampler
            .linux_samples(super::sysfs(root.path()), Some(Duration::from_secs(1)))
            .pop()
            .unwrap()
    };
    let first = read(&mut sampler);
    assert_eq!(first.total_rx, Reading::Value(1234));
    assert!(first.rx_bps.is_unavailable());
    assert!(first.packets.is_none());
    std::fs::write(dir.join("rx_bytes"), "invalid").unwrap();
    std::fs::write(dir.join("tx_bytes"), "5680").unwrap();
    let incomplete = read(&mut sampler);
    assert!(incomplete.total_rx.is_unavailable());
    assert_eq!(incomplete.tx_bps, Reading::Value(2.));
    std::fs::write(dir.join("rx_bytes"), "5000").unwrap();
    assert!(read(&mut sampler).rx_bps.is_unavailable());
    for (counter, value) in [
        ("rx_packets", "41"),
        ("tx_packets", "23"),
        ("rx_errors", "3"),
        ("tx_errors", "1"),
    ] {
        std::fs::write(dir.join(counter), value).unwrap();
    }
    let packets = read(&mut sampler).packets.unwrap();
    assert_eq!(packets.totals, [41, 23].map(Reading::Value));
    assert_eq!(packets.errors, [3, 1].map(Reading::Value));
    assert_eq!(packets.drops, [Reading::Unavailable; 2]);
    assert_eq!(packets.multicast, None);
    std::fs::write(dir.join("multicast"), "18\n").unwrap();
    std::fs::write(dir.join("rx_dropped"), "0").unwrap();
    std::fs::write(dir.join("tx_dropped"), "11").unwrap();
    assert!(packets.per_second.iter().all(Reading::is_unavailable));
    std::fs::write(dir.join("rx_packets"), "46").unwrap();
    let packets = read(&mut sampler).packets.unwrap();
    assert_eq!(packets.per_second, [5., 0.].map(Reading::Value));
    assert_eq!(
        packets.multicast,
        Some([Reading::Value(18), Reading::Unavailable])
    );
    assert_eq!(packets.drops, [0, 11].map(Reading::Value));
}
