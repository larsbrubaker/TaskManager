//! Reusable telemetry instruments for the dashboard and detail pages.

mod trace;
pub(super) use trace::LinkedCursor;
pub use trace::{TraceGraph, SAMPLES};

mod display;
pub use display::Display;
mod gauge;
pub(super) mod transition;
pub use gauge::{Gauge, Needle};

pub mod file_map;
pub mod indicator;
