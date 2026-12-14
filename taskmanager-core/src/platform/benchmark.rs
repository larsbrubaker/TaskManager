//! CPU work and the asynchronous desktop benchmark protocol. The browser runs
//! this same kernel in short batches, without claiming a multi-thread score.
use std::sync::mpsc::Receiver;

pub const STEPS: usize = 64;
pub const BLOCK: u64 = 8192;
#[derive(Clone)]
pub struct Progress {
    pub adapter: Option<String>,
    pub completed: usize,
    pub workers: usize,
    pub first: f64,
    pub second: Option<f64>,
}
pub type BenchmarkJob = Receiver<Result<Progress, String>>;
pub type StartGpu = fn() -> Result<BenchmarkJob, String>;
pub type StartDisk = fn(DiskPattern) -> Result<BenchmarkJob, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskPattern {
    Sequential,
    Random,
}
impl DiskPattern {
    pub const BATCH_BYTES: usize = 1024 * 1024;
    pub const FILE_BYTES: usize = Self::BATCH_BYTES * (STEPS / 2);
    pub fn block_bytes(self) -> usize {
        match self {
            Self::Sequential => Self::BATCH_BYTES,
            Self::Random => 4096,
        }
    }
}
pub type StartCpu = fn(CpuKernel) -> Result<BenchmarkJob, String>;

/// Dependent chains measure iteration throughput, not an inferred instruction count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuKernel {
    Integer,
    Float,
}

impl CpuKernel {
    pub fn seed(self, worker: usize) -> Chain {
        match self {
            Self::Integer => Chain::Integer(worker as u64 + 7),
            Self::Float => Chain::Float(0.25 + (worker % 64) as f64 / 256.),
        }
    }
}

pub enum Chain {
    Integer(u64),
    Float(f64),
}

impl Chain {
    pub fn step(&mut self) {
        match self {
            Self::Integer(x) => {
                for _ in 0..BLOCK {
                    *x = x.rotate_left(17).wrapping_mul(0x9e3779b97f4a7c15) ^ x.wrapping_add(53);
                }
            }
            Self::Float(x) => {
                // Logistic map. This coefficient keeps the chain away from
                // denormals and overflow without a branch inside the timed loop.
                for _ in 0..BLOCK {
                    *x = (3.91 * *x) * (1. - *x);
                }
            }
        }
        std::hint::black_box(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn float_workers_stay_finite_and_keep_advancing() {
        for id in 0..64 {
            let mut chain = CpuKernel::Float.seed(id);
            let mut last = 0.;
            for _ in 0..8 {
                chain.step();
                let Chain::Float(x) = chain else { panic!() };
                assert!(x > 0. && x < 1.);
                assert_ne!(x, last);
                last = x;
            }
        }
    }
}

/// A download has no fixed batch count. A stream without a Content-Length
/// reports progress against the byte limit until the worker confirms EOF.
pub const DOWNLOAD_LIMIT: usize = 32 * 1024 * 1024;
pub const DOWNLOAD_SECONDS: u64 = 20;
pub type StartDownload = fn(&str) -> Result<DownloadJob, String>;
#[derive(Clone, Copy, Debug)]
pub struct Transfer {
    pub bytes: usize,
    pub goal: usize,
    pub average_mbps: f64,
    pub peak_mbps: Option<f64>,
    pub complete: bool,
}

pub struct DownloadJob {
    pub host: String,
    pub samples: Receiver<Result<Transfer, String>>,
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Drop for DownloadJob {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
