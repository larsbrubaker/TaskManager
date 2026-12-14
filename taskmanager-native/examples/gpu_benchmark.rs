//! Run the desktop compute benchmark and verify hardware readback without a window.
mod benchmark_preview;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    benchmark_preview::run("gpu", &[(5, "compute")], None)
}
