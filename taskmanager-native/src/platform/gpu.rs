//! Accelerator discovery runs only when machine information is refreshed.
//! Keep per-tick sampling independent of the UI and of benchmark workloads.
#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
pub use apple::Sampler;
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::Sampler;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Sampler;
