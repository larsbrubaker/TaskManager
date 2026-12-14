//! Measure temporary file throughput from the desktop UI without a window.
mod benchmark_preview;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    benchmark_preview::run("disk", &[(3, "sequential"), (4, "random")], None)
}
