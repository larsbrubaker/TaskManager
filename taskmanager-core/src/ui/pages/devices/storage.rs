//! Per-direction request sizes use bytes and completions from the same interval.
use super::{display, mean_bytes, Device};
use crate::{
    format::{format_bytes, format_count},
    telemetry::DiskSample,
};

pub(super) fn operations(device: &mut Device, disk: &DiskSample) {
    if let Some([read, write]) = disk.iops {
        device.stat(
            "Avg read size",
            display(mean_bytes(disk.read_bps, read), format_bytes),
        );
        device.stat(
            "Avg write size",
            display(mean_bytes(disk.write_bps, write), format_bytes),
        );
    }
    for (pair, names) in [
        (disk.operations, ["Read requests", "Write requests"]),
        (disk.errors, ["Read errors", "Write errors"]),
        (disk.retries, ["Read retries", "Write retries"]),
    ] {
        if let Some(counts) = pair {
            for (name, value) in names.into_iter().zip(counts) {
                device.stat(name, display(value, format_count));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Reading::*;

    #[test]
    fn reject_broken_rates_and_preserve_missing_directions() {
        for rate in [f64::NAN, f64::INFINITY, -1.] {
            assert_eq!(mean_bytes(Value(rate), Value(1.)), Unavailable);
            assert_eq!(mean_bytes(Value(1.), Value(rate)), Unavailable);
        }
        assert_eq!(mean_bytes(Value(1.), Value(f64::MIN_POSITIVE)), Unavailable);
        assert_eq!(mean_bytes(Unsupported, Value(10.)), Unsupported);
        assert_eq!(mean_bytes(Value(10.), Value(4.)), Value(3));
    }
}
