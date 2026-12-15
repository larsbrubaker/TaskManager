//! Per-direction request sizes use bytes and completions from the same interval.
use super::{display, Device};
use crate::{
    format::{format_bytes, format_count},
    telemetry::DiskSample,
    Reading,
};

fn mean_bytes(bytes: Reading<f64>, operations: Reading<f64>) -> Reading<u64> {
    bytes.and_then(|bytes| {
        operations.and_then(|ops| {
            if !bytes.is_finite() || bytes < 0. || !ops.is_finite() || ops <= 0. {
                return Reading::Unavailable;
            }
            let mean = (bytes / ops).round();
            (mean < u64::MAX as f64).then_some(mean as u64).into()
        })
    })
}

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
    use Reading::*;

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
