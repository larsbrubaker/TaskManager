//! Native single-thread and parallel CPU passes. One coordinator counts work
//! over shared wall time. Dropping the receiver stops the next batch.
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use taskmanager_core::platform::benchmark::{BenchmarkJob, CpuKernel, Progress, BLOCK, STEPS};

pub fn start(kernel: CpuKernel) -> Result<BenchmarkJob, String> {
    let workers = thread::available_parallelism()
        .map_err(|e| e.to_string())?
        .get();
    start_with(kernel, workers.min(64), Duration::from_millis(25))
}

fn start_with(kernel: CpuKernel, workers: usize, batch: Duration) -> Result<BenchmarkJob, String> {
    let (send, recv) = mpsc::channel();
    let queue = agg_gui::ui_thread::current_queue();
    thread::Builder::new()
        .name("taskmanager-cpu".into())
        .spawn(move || {
            let mut progress = Progress {
                adapter: None,
                completed: 0,
                workers,
                first: 0.,
                second: None,
            };
            for n in [1, workers] {
                let result = phase(kernel, n, batch, |rate| {
                    progress.completed += 1;
                    if progress.completed <= STEPS / 2 {
                        progress.first = rate;
                    } else {
                        progress.second = Some(rate);
                    }
                    let keep = send.send(Ok(progress.clone())).is_ok();
                    queue.signal_async_state_change();
                    keep
                });
                match result {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(e) => {
                        let _ = send.send(Err(e.to_string()));
                        queue.signal_async_state_change();
                        return;
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(recv)
}

fn phase(
    kernel: CpuKernel,
    workers: usize,
    batch: Duration,
    mut report: impl FnMut(f64) -> bool,
) -> std::io::Result<bool> {
    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicU64::new(0));
    // Stop scoped workers on every exit, including a panic in the reporter.
    struct StopOnExit<'a>(&'a AtomicBool);
    impl Drop for StopOnExit<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    thread::scope(|scope| {
        let _guard = StopOnExit(&stop);
        let (ready, started) = mpsc::channel();
        for id in 0..workers {
            let (done, total, ready) = (stop.clone(), count.clone(), ready.clone());
            thread::Builder::new()
                .name(format!("cpu-pass-{id}"))
                .spawn_scoped(scope, move || {
                    let mut chain = kernel.seed(id);
                    chain.step();
                    if ready.send(()).is_err() {
                        return;
                    }
                    while !done.load(Ordering::Relaxed) {
                        chain.step();
                        total.fetch_add(BLOCK, Ordering::Relaxed);
                    }
                })?;
        }
        drop(ready);
        for _ in 0..workers {
            if started.recv().is_err() {
                return Err(std::io::Error::other("Worker did not start"));
            }
        }
        let initial = count.load(Ordering::Relaxed);
        let start = Instant::now();
        let mut complete = true;
        for _ in 0..STEPS / 2 {
            thread::sleep(batch);
            let work = count.load(Ordering::Relaxed) - initial;
            if !report(work as f64 / start.elapsed().as_secs_f64() / 1e6) {
                complete = false;
                break;
            }
        }
        Ok(complete)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_passes_and_cancellation() {
        agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        for kernel in [CpuKernel::Integer, CpuKernel::Float] {
            let job = start_with(kernel, 2, Duration::from_millis(2)).unwrap();
            for i in 1..=STEPS {
                let sample = job.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
                assert_eq!(sample.completed, i);
                assert_eq!(sample.second.is_some(), i > STEPS / 2);
                if i == STEPS {
                    assert!(sample.first > 0. && sample.second.unwrap() > 0.);
                }
            }
        }
        assert!(!phase(CpuKernel::Integer, 2, Duration::from_millis(1), |_| false).unwrap());
    }
}
