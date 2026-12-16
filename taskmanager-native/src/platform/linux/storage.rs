//! Enumerate whole, hardware-backed devices once per inventory refresh.
//! Keep partitions and stacked devices for root resolution only: their
//! counters would include the same requests as the underlying drives.
use std::{
    collections::HashSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};
use taskmanager_core::{
    platform::parse::block::{capacity, BlockStats},
    telemetry::{DiskInfo, DiskKind, DiskSample},
    Reading,
};

fn text(dir: &Path, key: &str) -> Option<String> {
    let data = fs::read_to_string(dir.join(key)).ok()?;
    let value = data.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn backing_drives(root: &Path) -> HashSet<PathBuf> {
    let mut pending = vec![root.to_path_buf()];
    let mut visited = HashSet::new();
    let mut drives = HashSet::new();
    while let Some(link) = pending.pop() {
        let Ok(mut path) = link.canonicalize() else {
            continue;
        };
        if path.join("partition").exists() {
            path.pop();
        }
        if !visited.insert(path.clone()) {
            continue;
        }
        if let Ok(dependencies) = path.join("slaves").read_dir() {
            pending.extend(dependencies.flatten().map(|entry| entry.path()));
        }
        if path.join("device").exists() {
            drives.insert(path);
        }
    }
    drives
}

#[derive(PartialEq)]
struct Identity {
    inode: u64,
    sequence: Option<String>,
}
impl Identity {
    fn read(path: &Path) -> Option<Self> {
        Some(Self {
            inode: fs::metadata(path).ok()?.ino(),
            sequence: text(path, "diskseq"),
        })
    }
}
struct Drive {
    info: DiskInfo,
    path: PathBuf,
    identity: Identity,
    previous: Option<BlockStats>,
}
impl Drive {
    fn discover(link: &Path, system: &HashSet<PathBuf>) -> Option<Self> {
        let path = link.canonicalize().ok()?;
        if !path.join("device").exists()
            || path.join("partition").exists()
            || !path.join("stat").is_file()
        {
            return None;
        }
        let identity = Identity::read(&path)?;
        let size = capacity(&text(&path, "size")?)?;
        let id = path.file_name()?.to_str()?.to_owned();
        let model = text(&path, "device/model").or_else(|| text(&path, "device/name"));
        // virtio exposes a scheduling hint, not the host's storage medium.
        let virtual_disk = path
            .join("device/driver")
            .read_link()
            .is_ok_and(|p| p.ends_with("virtio_blk"));
        let kind = if virtual_disk {
            DiskKind::Virtual
        } else {
            match text(&path, "queue/rotational").as_deref() {
                Some("1") => DiskKind::Hdd,
                Some("0") => DiskKind::Ssd,
                _ => DiskKind::Unknown,
            }
        };
        let info = DiskInfo {
            id: id.clone(),
            name: model.clone().unwrap_or(id),
            model: model.into(),
            capacity: Reading::Value(size),
            // The size and transfer counters still use 512-byte sectors.
            block_bytes: text(&path, "queue/logical_block_size").and_then(|s| s.parse().ok()),
            is_system: system.contains(&path),
            kind,
        };
        Some(Self {
            info,
            path,
            identity,
            previous: None,
        })
    }

    fn sample(&mut self, elapsed: Option<Duration>) -> DiskSample {
        let counters = text(&self.path, "stat")
            .and_then(|s| BlockStats::parse(&s))
            .filter(|_| Identity::read(&self.path).as_ref() == Some(&self.identity));
        // Reusing a device name cannot attach a replacement to the old
        // series. An unreadable tick also invalidates the rate baseline.
        let previous = std::mem::replace(&mut self.previous, counters);
        let id = self.info.id.clone();
        match counters {
            Some(c) => c.sample(id, previous, elapsed),
            None => DiskSample {
                id,
                operations: Some([Reading::Unavailable; 2]),
                iops: Some([Reading::Unavailable; 2]),
                ..Default::default()
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct Sampler(Vec<Drive>);
impl Sampler {
    #[cfg(target_os = "linux")]
    pub(crate) fn discover(&mut self, disks: &mut Vec<DiskInfo>) {
        let root = fs::metadata("/").ok().map(|m| {
            let dev = m.dev();
            PathBuf::from(format!(
                "/sys/dev/block/{}:{}",
                libc::major(dev),
                libc::minor(dev)
            ))
        });
        self.discover_at(Path::new("/sys/block"), root.as_deref(), disks);
    }

    fn discover_at(&mut self, blocks: &Path, root: Option<&Path>, disks: &mut Vec<DiskInfo>) {
        let system = root.map(backing_drives).unwrap_or_default();
        let mut drives: Vec<_> = blocks
            .read_dir()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Drive::discover(&e.path(), &system))
            .collect();
        drives.sort_by(|a, b| {
            b.info
                .is_system
                .cmp(&a.info.is_system)
                .then(a.info.id.cmp(&b.info.id))
        });
        drives.dedup_by(|a, b| a.info.id == b.info.id);
        for drive in &mut drives {
            if let Some(old) = self
                .0
                .iter()
                .find(|d| d.path == drive.path && d.identity == drive.identity)
            {
                drive.previous = old.previous;
            }
        }
        self.0 = drives;
        // Retain the caller's mounted-volume list if sysfs isn't exposed.
        if !self.0.is_empty() {
            *disks = self.0.iter().map(|d| d.info.clone()).collect();
        }
    }

    pub(crate) fn sample(&mut self, elapsed: Option<Duration>) -> Option<Vec<DiskSample>> {
        (!self.0.is_empty()).then(|| self.0.iter_mut().map(|d| d.sample(elapsed)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn block(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join("queue")).unwrap();
        fs::write(dir.join("size"), "2097152\n").unwrap();
        fs::write(dir.join("stat"), "10 0 8 20 2 0 4 10 0 8 32\n").unwrap();
        fs::write(dir.join("queue/rotational"), "0\n").unwrap();
        dir
    }
    #[test]
    fn root_on_stacked_partitions_is_counted_once_per_backing_device() {
        let temp = tempfile::tempdir().unwrap();
        let blocks = temp.path();
        let system = block(blocks, "dm-0");
        let raid = block(blocks, "md0");
        let ordinary = block(blocks, "sda");
        fs::create_dir(ordinary.join("device")).unwrap();
        fs::write(ordinary.join("queue/rotational"), "1").unwrap();
        block(blocks, "loop0");
        let empty = block(blocks, "sr0");
        fs::create_dir(empty.join("device")).unwrap();
        fs::write(empty.join("size"), "0").unwrap();
        for stack in [&system, &raid] {
            fs::create_dir(stack.join("slaves")).unwrap();
        }
        symlink(&raid, system.join("slaves/md0")).unwrap();
        for name in ["nvme1n1", "nvme0n1"] {
            let drive = block(blocks, name);
            fs::create_dir(drive.join("device")).unwrap();
            fs::write(drive.join("queue/logical_block_size"), "4096\n").unwrap();
            fs::write(drive.join("device/model"), "  Example NVMe   \n").unwrap();
            for n in 1..=2 {
                let part = block(&drive, &format!("{name}p{n}"));
                fs::write(part.join("partition"), n.to_string()).unwrap();
                symlink(&part, raid.join(format!("slaves/{name}p{n}"))).unwrap();
            }
        }
        let mut sampler = Sampler::default();
        let mut info = Vec::new();
        sampler.discover_at(blocks, Some(&system), &mut info);
        assert_eq!(
            info.iter()
                .map(|i| (i.id.as_str(), i.is_system))
                .collect::<Vec<_>>(),
            [("nvme0n1", true), ("nvme1n1", true), ("sda", false)]
        );
        assert_eq!(info[0].capacity, Reading::Value(1 << 30));
        assert_eq!(info[0].block_size(), Some(4096));
        assert_eq!(info[2].block_size(), None);
        assert_eq!(info[0].name, "Example NVMe");
        assert_eq!(info[0].kind, DiskKind::Ssd);
        assert_eq!(info[2].kind, DiskKind::Hdd);
    }
    #[test]
    fn refresh_keeps_rates_but_missing_and_replaced_devices_break_the_baseline() {
        let temp = tempfile::tempdir().unwrap();
        let blocks = temp.path();
        let mut sampler = Sampler::default();
        let mut disks = vec![DiskInfo {
            id: "/".into(),
            ..Default::default()
        }];
        sampler.discover_at(blocks, None, &mut disks);
        assert_eq!(disks[0].id, "/");
        assert!(sampler.sample(None).is_none());
        let drive = block(blocks, "vda");
        fs::create_dir(drive.join("device")).unwrap();
        fs::write(drive.join("diskseq"), "7").unwrap();
        symlink(
            "/sys/bus/virtio/drivers/virtio_blk",
            drive.join("device/driver"),
        )
        .unwrap();
        let read = |s: &mut Sampler| {
            s.sample(Some(Duration::from_millis(500)))
                .unwrap()
                .remove(0)
        };
        sampler.discover_at(blocks, Some(&drive), &mut disks);
        assert_eq!(disks[0].kind, DiskKind::Virtual);

        assert!(read(&mut sampler).active_pct.is_unavailable());
        sampler.discover_at(blocks, Some(&drive), &mut disks);
        let stat = drive.join("stat");
        let current = "14 1 16 24 3 0 8 13 1 158 480";
        fs::write(&stat, current).unwrap();
        let second = read(&mut sampler);
        assert_eq!(second.active_pct, Reading::Value(30.));
        assert_eq!(second.response_ms, Reading::Value(1.4));
        assert_eq!(second.read_bps, Reading::Value(8192.));
        fs::write(&stat, "truncated").unwrap();
        let lost = read(&mut sampler);
        assert!(lost.total_read.is_unavailable());
        assert_eq!(lost.operations, Some([Reading::Unavailable; 2]));
        fs::write(&stat, current).unwrap();
        assert!(read(&mut sampler).read_bps.is_unavailable());
        assert_eq!(read(&mut sampler).read_bps, Reading::Value(0.));
        fs::write(drive.join("diskseq"), "8").unwrap();
        let lost = read(&mut sampler);
        assert!(lost.total_read.is_unavailable());
        assert_eq!(lost.operations, Some([Reading::Unavailable; 2]));
        sampler.discover_at(blocks, None, &mut disks);
        assert!(read(&mut sampler).read_bps.is_unavailable());
    }
}

/// Set TASKMANAGER_CHECK_DISK on a Linux host whose root has a block device.
/// Capture only the storage inventory (no processes, host names or addresses).
#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_disk_reaches_performance() {
    use agg_gui::{ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
    use std::{sync::Arc, time::Instant};
    use taskmanager_core::{
        build_app, install_theme_and_fonts, AppState, MachineInfo, SeriesId, Snapshot, ThemeChoice,
    };
    if std::env::var_os("TASKMANAGER_CHECK_DISK").is_none() {
        return;
    }
    let mut sampler = Sampler::default();
    let mut machine = MachineInfo::default();
    sampler.discover(&mut machine.disks);
    let drive = machine.system_disk().expect("block-backed root").clone();
    eprintln!("{} drives, root {drive:?}", machine.disks.len());
    let id = drive.id;
    // Independently bracket the sysfs sample with the kernel's aggregate
    // diskstats report to allow requests to complete during the reads.
    let totals = || {
        let raw = fs::read_to_string("/proc/diskstats").unwrap();
        let fields = raw
            .lines()
            .map(|l| l.split_ascii_whitespace().collect::<Vec<_>>())
            .find(|row| row.get(2) == Some(&id.as_str()))
            .expect("diskstats row");
        let field = |n: usize| fields[n].parse::<u64>().unwrap();
        [
            field(5) * 512,
            field(9) * 512,
            field(3),
            field(7),
            field(13),
        ]
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Arc::new(machine));
    state.set_theme(ThemeChoice::Dark);
    let preview = std::env::var_os("TASKMANAGER_DISK_PREVIEW");
    let mut previous = None;
    let mut last_busy = 0.;
    let mut last_pending = None;
    let mut weighted_bounds = None;
    let mut last_depth = None;
    let mut requests = [Reading::Unavailable; 2];
    let mut timed = 0;
    // Optional bounded test traffic for an otherwise idle disposable VM.
    // The file is unlinked on creation. Normal hardware checks are read-only.
    let mut exercise = std::env::var_os("TASKMANAGER_DISK_EXERCISE")
        .map(|dir| tempfile::tempfile_in(dir).unwrap());
    for generation in 1..=if preview.is_some() { 61 } else { 6 } {
        if previous.is_some() {
            std::thread::sleep(Duration::from_millis(120));
        }
        if let Some(file) = exercise
            .as_mut()
            .filter(|_| generation > 1 && generation % 10 != 0)
        {
            use std::io::Write;
            file.write_all(&vec![
                generation as u8;
                (1 + generation as usize % 8) * 65536
            ])
            .unwrap();
            file.sync_data().unwrap();
        }
        let before = totals();
        let now = Instant::now();
        let elapsed = previous.replace(now).map(|old| now.duration_since(old));
        let mut snapshot = Snapshot::new(now);
        snapshot.elapsed = elapsed.unwrap_or_default();
        snapshot.generation = generation;
        snapshot.disks = sampler.sample(elapsed).unwrap();
        let after = totals();
        let sample = snapshot.disk(&id).unwrap();
        assert!(sample.in_flight.is_some());
        last_pending = sample.in_flight;
        last_depth = sample.avg_queue;
        if let Some((low, high)) = weighted_bounds.replace((before[4], after[4])) {
            // Bracket the weighted milliseconds for both interval endpoints.
            let ms = elapsed.unwrap().as_secs_f64() * 1000.;
            let min = (before[4].saturating_sub(high) as f64 / ms) as f32;
            let max = (after[4].saturating_sub(low) as f64 / ms) as f32;
            assert!((min..=max).contains(&last_depth.unwrap()));
        } else {
            assert!(last_depth.is_none());
        }
        requests = sample.operations.unwrap();
        for (i, total) in [sample.total_read, sample.total_written]
            .into_iter()
            .chain(requests)
            .enumerate()
        {
            assert!((before[i]..=after[i]).contains(total.value().unwrap()));
        }
        if generation == 1 {
            assert!(sample.active_pct.is_unavailable());
        } else {
            last_busy = *sample.active_pct.value().unwrap();
            assert!((0.0..=100.).contains(&last_busy));
            assert!(sample.iops.unwrap().iter().all(Reading::is_value));
            timed += usize::from(sample.response_ms.is_value());
        }
        state.ingest(Arc::new(snapshot));
    }
    eprintln!("{timed} intervals with completed requests");
    if exercise.is_some() {
        assert!(timed > 0);
    }
    state.show_performance(SeriesId::DiskRead(id));
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 700);
    std::thread::sleep(Duration::from_millis(380));
    app.layout(Size::new(1100., 700.));
    app.paint(&mut GfxCtx::new(&mut fb));
    let depth = find_widget_by_id(app.root(), "disk-queue")
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<Label>())
        .unwrap();
    let average = last_depth.unwrap();
    if average > 0. && average < 0.005 {
        assert_eq!(depth.text_str(), "<0.01");
    } else {
        assert_eq!(depth.text_str(), format!("{average:.2}"));
    }
    let pending = find_widget_by_id(app.root(), "disk-in-flight")
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<Label>())
        .unwrap();
    assert_eq!(pending.text_str(), last_pending.unwrap().to_string());
    let label = find_widget_by_id(app.root(), "disk-activity")
        .and_then(|w| w.as_any())
        .and_then(|a| a.downcast_ref::<Label>())
        .unwrap();
    assert_eq!(
        label.text_str(),
        taskmanager_core::format::format_percent(last_busy.into())
    );
    for (name, value) in ["stat-Read requests", "stat-Write requests"]
        .into_iter()
        .zip(requests)
    {
        let shown = find_widget_by_id(app.root(), name)
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<Label>())
            .unwrap();
        assert_eq!(
            shown.text_str(),
            taskmanager_core::format::format_count(value.into_value().unwrap())
        );
    }
    if let Some(path) = preview {
        fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
}
