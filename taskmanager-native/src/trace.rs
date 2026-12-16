//! .tmtrace v1: magic/version, little-endian u32 sample count, then a machine
//! chunk and one chunk per (clock offset, snapshot). Each chunk has a u32 byte
//! length and one checksummed zstd frame containing UTF-8 JSON. A u32 report
//! count and that many (sample index, request, report) chunks follow.
use std::{
    fs::File,
    io::{self, BufReader, Read, Write},
    path::Path,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use taskmanager_core::state::recorder::{MAX_REPORTS, MAX_REPORT_ROWS};
use taskmanager_core::{
    state::recorder::{FileJob, FileResult, Trace, MAX_FRAMES, MAX_ROWS},
    MachineInfo, Snapshot,
};

const MAGIC: &[u8; 8] = b"TMTRACE\x01";
const CHUNK: usize = 16 * 1024 * 1024;
const TOTAL: usize = 1024 * 1024 * 1024;
const MAX_SPAN: Duration = Duration::from_secs(7 * 86400);

pub fn start(trace: Option<Trace>) -> Result<FileJob, String> {
    let (tx, rx) = mpsc::channel();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("trace-file".into())
        .spawn(move || {
            let result = choose(trace).map_err(|e| e.to_string());
            let _ = tx.send(result);
            queue.signal_async_state_change();
        })
        .map_err(|e| e.to_string())?;
    Ok(rx)
}
fn choose(trace: Option<Trace>) -> io::Result<FileResult> {
    let dialog = rfd::FileDialog::new().add_filter("TaskManager", &["tmtrace"]);
    if let Some(trace) = trace {
        let Some(path) = dialog.set_file_name("Recording.tmtrace").save_file() else {
            return Ok(FileResult::Cancelled);
        };
        save(&path, &trace)?;
        Ok(FileResult::Saved)
    } else {
        let Some(path) = dialog.pick_file() else {
            return Ok(FileResult::Cancelled);
        };
        let trace = read_trace(BufReader::new(File::open(path)?))?;
        let indexed =
            taskmanager_core::state::recorder::IndexedTrace::new(trace).map_err(|e| invalid(&e))?;
        Ok(FileResult::Opened(Box::new(indexed)))
    }
}

fn save(path: &Path, trace: &Trace) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    write_trace(&mut file, trace)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn chunk(out: &mut impl Write, item: impl serde::Serialize, budget: &mut usize) -> io::Result<()> {
    let bytes = serde_json::to_vec(&item)?;
    if bytes.len() > CHUNK || bytes.len() > *budget {
        return Err(invalid("Trace too large"));
    }
    *budget -= bytes.len();
    let mut encoder = zstd::Encoder::new(Vec::new(), 3)?;
    encoder.include_checksum(true)?;
    encoder.write_all(&bytes)?;
    let data = encoder.finish()?;
    if data.len() > CHUNK {
        return Err(invalid("Compressed chunk too large"));
    }
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(&data)
}
fn write_trace(mut out: impl Write, trace: &Trace) -> io::Result<()> {
    let Some(first) = trace.samples.first() else {
        return Err(invalid("Empty trace"));
    };
    if trace.samples.len() > MAX_FRAMES {
        return Err(invalid("Too many frames"));
    }
    out.write_all(MAGIC)?;
    out.write_all(&(trace.samples.len() as u32).to_le_bytes())?;
    let mut budget = TOTAL;
    chunk(&mut out, trace.machine.as_ref(), &mut budget)?;
    let mut prev = (0, Duration::ZERO, 0);
    for s in &trace.samples {
        let offset = s
            .taken_at
            .checked_duration_since(first.taken_at)
            .ok_or_else(|| invalid("Invalid sample time"))?;
        validate(&mut prev, offset, s)?;
        chunk(&mut out, (offset, s.as_ref()), &mut budget)?;
    }
    if trace.reports.len() > MAX_REPORTS {
        return Err(invalid("Too many reports"));
    }
    out.write_all(&(trace.reports.len() as u32).to_le_bytes())?;
    for (index, request, report) in &trace.reports {
        chunk(&mut out, (*index, *request, report.as_ref()), &mut budget)?;
    }
    Ok(())
}
fn number(input: &mut impl Read) -> io::Result<usize> {
    let mut buf = [0; 4];
    input.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf) as usize)
}
fn decode<T: serde::de::DeserializeOwned>(
    input: &mut impl Read,
    budget: &mut usize,
) -> io::Result<T> {
    let len = number(input)?;
    if !(1..=CHUNK).contains(&len) {
        return Err(invalid("Bad chunk size"));
    }
    let mut compressed = vec![0; len];
    input.read_exact(&mut compressed)?;
    let mut decoder = zstd::Decoder::with_buffer(compressed.as_slice())?;
    decoder.window_log_max(24)?;
    let mut data = Vec::new();
    let limit = CHUNK.min(*budget);
    decoder.take(limit as u64 + 1).read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(invalid("Trace too large"));
    }
    *budget -= data.len();
    Ok(serde_json::from_slice(&data)?)
}
fn validate(prev: &mut (u64, Duration, usize), offset: Duration, s: &Snapshot) -> io::Result<()> {
    let count = prev.2 + s.processes.value().map_or(0, |p| p.len());
    if count > MAX_ROWS
        || offset > MAX_SPAN
        || offset < prev.1
        || (prev.0 == 0 && !offset.is_zero())
        || s.generation <= prev.0
    {
        return Err(invalid("Invalid sample order, duration or process count"));
    }
    *prev = (s.generation, offset, count);
    Ok(())
}
fn read_trace(mut input: impl Read) -> io::Result<Trace> {
    let mut magic = [0; 8];
    input.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("Unsupported trace format or version"));
    }
    let count = number(&mut input)?;
    if !(1..=MAX_FRAMES).contains(&count) {
        return Err(invalid("Invalid number of frames"));
    }
    let mut budget = TOTAL;
    let machine: MachineInfo = decode(&mut input, &mut budget)?;
    if machine.cpu.logical_cores > 65536 {
        return Err(invalid("Invalid CPU count"));
    }
    let mut samples = Vec::with_capacity(count);
    let base = Instant::now();
    let mut prev = (0, Duration::ZERO, 0);
    for _ in 0..count {
        let (offset, mut s): (Duration, Snapshot) = decode(&mut input, &mut budget)?;
        validate(&mut prev, offset, &s)?;
        s.taken_at = base
            .checked_add(offset)
            .ok_or_else(|| invalid("Invalid sample time"))?;
        samples.push(Arc::new(s));
    }
    let report_count = number(&mut input)?;
    if report_count > MAX_REPORTS {
        return Err(invalid("Too many reports"));
    }
    let mut reports = Vec::with_capacity(report_count);
    let mut rows = 0;
    for _ in 0..report_count {
        use taskmanager_core::platform::inventory::{Report, Request};
        let (index, request, report): (usize, Request, Report) = decode(&mut input, &mut budget)?;
        rows += report.rows.len();
        if index >= count || rows > MAX_REPORT_ROWS {
            return Err(invalid("Invalid inventory report"));
        }
        reports.push((index, request, Arc::new(report)));
    }
    if input.read(&mut [0])? != 0 {
        return Err(invalid("Unexpected data after last frame"));
    }
    Ok(Trace {
        reports,
        machine: Arc::new(machine),
        samples,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::{process::ProcessRow, ProcessKey, ProcessTable, Reading};
    fn example() -> Trace {
        let now = Instant::now();
        let mut s = Snapshot::new(now);
        s.generation = 9;
        s.processes = Reading::Value(ProcessTable::new(vec![ProcessRow::new(
            ProcessKey::new(42, 98),
            "Saved task",
        )]));
        s.cpu.total_pct = Reading::Unsupported;
        let mut next = s.clone();
        next.generation += 2;
        next.taken_at += Duration::from_millis(1370);
        next.cpu.total_pct = Reading::Value(75.);
        Trace {
            reports: vec![(
                1,
                taskmanager_core::platform::inventory::Request::Services,
                Arc::new(taskmanager_core::platform::inventory::Report {
                    note: "At sample two".into(),
                    ..Default::default()
                }),
            )],
            machine: Arc::default(),
            samples: vec![Arc::new(s), Arc::new(next)],
        }
    }
    #[test]
    fn old_disk_reports_survive_opening_and_resaving_a_recording() {
        use taskmanager_core::platform::inventory::{Report, Request};
        let mut trace = example();
        let mut volume = Report::default();
        volume.capacity.insert("/".into(), (42, 120));
        let mut files = Report::default();
        files.scan.get_or_insert_default().bytes = 42;
        files.file_sizes.push(42);
        trace.reports.push((0, Request::Volumes, Arc::new(volume)));
        trace.reports.push((1, Request::Downloads, Arc::new(files)));
        for _ in 0..2 {
            let mut buf = Vec::new();
            write_trace(&mut buf, &trace).unwrap();
            trace = read_trace(&buf[..]).unwrap();
        }
        assert_eq!(trace.samples.len(), 2);
        assert_eq!(trace.reports[0].1, Request::Services);
        assert_eq!(trace.reports[1].2.capacity["/"], (42, 120));
        assert_eq!(trace.reports[2].2.scan.as_ref().unwrap().bytes, 42);
        assert_eq!(trace.reports[2].2.file_sizes, [42]);
    }

    #[test]
    fn older_process_rows_leave_uptime_unavailable() {
        let mut json =
            serde_json::to_value(ProcessRow::new(ProcessKey::new(12, 34), "old")).unwrap();
        json.as_object_mut().unwrap().remove("uptime_secs").unwrap();
        let restored: ProcessRow = serde_json::from_value(json).unwrap();
        assert!(restored.uptime_secs.is_unavailable());
    }
    #[test]
    fn round_trip_preserves_samples_and_intervals() {
        let mut trace = example();
        Arc::make_mut(&mut trace.samples[1])
            .disks
            .push(taskmanager_core::telemetry::DiskSample {
                id: "disk0".into(),
                in_flight: Some(11),
                avg_queue: Some(2.625),
                latency_ms: Some([Reading::Unavailable, Reading::Value(1.25)]),
                errors: Some([Reading::Value(0), Reading::Unavailable]),
                retries: Some([Reading::Value(u64::MAX), Reading::Value(12)]),
                ..Default::default()
            });
        let cpu = &mut Arc::make_mut(&mut trace.machine).cpu;
        cpu.logical_cores = 4;
        cpu.numa_nodes = vec![2, 4, 2, 4];
        use taskmanager_core::telemetry::{SensorInfo, SensorKind, SensorSample};
        let sensor = SensorInfo {
            id: "media/floor/AVE".into(),
            name: "Video encode".into(),
            kind: SensorKind::Residency,
        };
        for (snapshot, value) in trace.samples.iter_mut().zip([
            taskmanager_core::Reading::Unavailable,
            taskmanager_core::Reading::Value(7.5),
        ]) {
            Arc::make_mut(snapshot).sensors.push(SensorSample {
                id: sensor.id.clone(),
                kind: sensor.kind,
                value,
            });
        }
        Arc::make_mut(&mut trace.machine).sensors.push(sensor);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.tmtrace");
        save(&file, &trace).unwrap();
        let out = read_trace(File::open(&file).unwrap()).unwrap();
        assert_eq!(out.machine, trace.machine);
        assert_eq!(out.samples[1].disks, trace.samples[1].disks);
        assert_eq!(out.reports[0].2.note, "At sample two");
        assert_eq!(
            out.samples[1].taken_at - out.samples[0].taken_at,
            Duration::from_millis(1370)
        );
        for (a, b) in trace.samples.iter().zip(out.samples.iter()) {
            let mut expected = a.as_ref().clone();
            expected.taken_at = b.taken_at;
            assert_eq!(&expected, b.as_ref());
        }
        let mut broken = trace;
        broken.samples.reverse();
        assert!(save(&file, &broken).is_err());
        assert!(read_trace(File::open(file).unwrap()).is_ok());
    }
    #[test]
    fn demo_machine_and_process_measurements_survive_file_io() {
        use taskmanager_core::{state::recorder::IndexedTrace, AppState};
        agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let _time = agg_gui::clock::scoped_virtual(None);
        let state = AppState::new();
        state.start_demo();
        let machine = state.telemetry().unwrap().machine().clone();
        let mut samples = Vec::new();
        for _ in 0..3 {
            agg_gui::clock::advance(Duration::from_secs(1));
            state.tick_demo();
            samples.push(state.telemetry().unwrap().latest().unwrap().clone());
        }
        let trace = Trace {
            machine,
            samples,
            reports: vec![],
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Demo.tmtrace");
        save(&file, &trace).unwrap();
        let loaded = read_trace(File::open(file).unwrap()).unwrap();
        assert_eq!(loaded.machine, trace.machine);
        assert_eq!(loaded.samples.len(), trace.samples.len());
        for (input, output) in trace.samples.iter().zip(&loaded.samples) {
            assert_eq!(input.memory, output.memory);
            assert_eq!(input.networks, output.networks);
            assert_eq!(input.disks, output.disks);
            assert_eq!(input.cpu, output.cpu);
            let before = input.processes.value().unwrap();
            let after = output.processes.value().unwrap();
            assert!(after.len() > 100);
            assert_eq!(before.len(), after.len());
            for row in before.rows() {
                let restored = after.get(&row.key).unwrap();
                assert_eq!(restored.name, row.name);
                assert!(row.uptime_secs.is_value());
                assert_eq!(restored.uptime_secs, row.uptime_secs);
                assert_eq!(restored.cpu_pct, row.cpu_pct);
                assert_eq!(restored.cpu_split, row.cpu_split);
                assert_eq!(restored.disk_read_bps, row.disk_read_bps);
                assert_eq!(restored.status, row.status);
            }
        }
        assert!(IndexedTrace::new(loaded).is_ok());
    }

    #[test]
    fn rejects_unknown_version_truncation_corruption_and_extra_bytes() {
        let mut data = Vec::new();
        write_trace(&mut data, &example()).unwrap();
        for end in [0, 10, 16, data.len() - 1] {
            assert!(read_trace(&data[..end]).is_err());
        }
        for i in [7, 11, 15, data.len() - 1] {
            data[i] ^= 255;
            assert!(read_trace(&data[..]).is_err());
            data[i] ^= 255;
        }
        data.push(0);
        assert!(read_trace(&data[..]).is_err());
    }
}
