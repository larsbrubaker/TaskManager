//! Measure single-thread and parallel CPU throughput through the desktop UI.
mod benchmark_preview;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    benchmark_preview::run("cpu", &[(0, "integer"), (2, "float")], None)
}
