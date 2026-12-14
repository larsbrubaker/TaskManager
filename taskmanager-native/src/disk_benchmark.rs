//! Single-queue, buffered filesystem throughput in the OS temporary directory.
//! Each block is written once and read once. Never open an existing user file.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    sync::mpsc,
    time::{Duration, Instant},
};
use taskmanager_core::platform::benchmark::{BenchmarkJob, DiskPattern, Progress, STEPS};

pub fn start(pattern: DiskPattern) -> Result<BenchmarkJob, String> {
    let (tx, rx) = mpsc::channel();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("taskmanager-disk-test".into())
        .spawn(move || {
            let result = tempfile::tempfile().and_then(|mut file| {
                measure(&mut file, pattern, |sample| {
                    let keep = tx.send(Ok(sample)).is_ok();
                    queue.signal_async_state_change();
                    keep
                })
            });
            if let Err(e) = result {
                let _ = tx.send(Err(format!("Temporary file test failed · {e}")));
                queue.signal_async_state_change();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(rx)
}

// Deterministic data and independent seek orders. A permutation avoids both
// repeated hot blocks and sparse holes left by random sampling with replacement.
fn next(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}
fn offsets(pattern: DiskPattern, mut seed: u64) -> Vec<u64> {
    let mut order: Vec<_> = (0..DiskPattern::FILE_BYTES)
        .step_by(pattern.block_bytes())
        .map(|offset| offset as u64)
        .collect();
    if pattern == DiskPattern::Random {
        for i in (1..order.len()).rev() {
            let j = next(&mut seed) as usize % (i + 1);
            order.swap(i, j);
        }
    }
    order
}

fn measure(
    file: &mut File,
    pattern: DiskPattern,
    mut report: impl FnMut(Progress) -> bool,
) -> io::Result<()> {
    let mut buffer = vec![0; DiskPattern::BATCH_BYTES];
    let mut seed = 0x915e_b793_8afa_b5c3;
    let mut progress = Progress {
        adapter: None,
        completed: 0,
        workers: 1,
        first: 0.,
        second: None,
    };
    let block = pattern.block_bytes();
    for writing in [true, false] {
        let order = offsets(pattern, if writing { 731 } else { 947 });
        file.rewind()?;
        let mut elapsed = Duration::ZERO;
        for (i, batch) in order.chunks_exact(buffer.len() / block).enumerate() {
            if writing {
                for word in buffer.as_chunks_mut::<8>().0.iter_mut() {
                    word.copy_from_slice(&next(&mut seed).to_ne_bytes());
                }
            }
            let start = Instant::now();
            for (&offset, data) in batch.iter().zip(buffer.chunks_exact_mut(block)) {
                if pattern == DiskPattern::Random {
                    file.seek(SeekFrom::Start(offset))?;
                }
                if writing {
                    file.write_all(data)?;
                } else {
                    file.read_exact(data)?;
                }
            }
            if writing {
                file.sync_data()?;
            }
            elapsed += start.elapsed();
            let rate = ((i + 1) * buffer.len()) as f64 / elapsed.as_secs_f64().max(1e-9) / 1e6;
            progress.completed += 1;
            if writing {
                progress.first = rate;
            } else {
                progress.second = Some(rate);
            }
            if !report(progress.clone()) {
                return Ok(());
            }
        }
    }
    debug_assert_eq!(progress.completed, STEPS);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_pass_visits_every_block_once() {
        let mut order = offsets(DiskPattern::Random, 731);
        assert_ne!(order, offsets(DiskPattern::Random, 947));
        order.sort_unstable();
        assert_eq!(order.len(), DiskPattern::FILE_BYTES / 4096);
        assert!(order
            .iter()
            .enumerate()
            .all(|(i, offset)| *offset == (i * 4096) as u64));
    }

    #[test]
    fn stop_ends_after_current_batch() {
        let mut file = tempfile::tempfile().unwrap();
        measure(&mut file, DiskPattern::Sequential, |p| {
            assert_eq!(p.completed, 1);
            false
        })
        .unwrap();
        assert_eq!(
            file.metadata().unwrap().len(),
            DiskPattern::BATCH_BYTES as u64
        );
    }

    #[test]
    fn both_patterns_report_separate_write_and_read_rates() {
        for pattern in [DiskPattern::Sequential, DiskPattern::Random] {
            let mut file = tempfile::tempfile().unwrap();
            let mut n = 0;
            let mut write = 0.;
            measure(&mut file, pattern, |p| {
                n += 1;
                assert_eq!(p.completed, n);
                assert!(p.first.is_finite() && p.first > 0.);
                if n <= STEPS / 2 {
                    write = p.first;
                    assert!(p.second.is_none());
                } else {
                    assert_eq!(p.first, write);
                    assert!(p.second.is_some_and(|v| v > 0. && v.is_finite()));
                }
                true
            })
            .unwrap();
            assert_eq!(n, STEPS);
            assert_eq!(
                file.metadata().unwrap().len(),
                DiskPattern::FILE_BYTES as u64
            );
        }
    }
}
