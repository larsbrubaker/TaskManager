//! One counter stream per physical medium, independent of APFS volume count.
//! Resolve the boot snapshot through its registry ancestors on discovery only.
use super::super::rates::{delta_between, per_second};
use super::registry::Object;
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};
use std::{ffi::CString, mem::MaybeUninit, time::Duration};
use taskmanager_core::{
    telemetry::{DiskInfo, DiskKind, DiskSample},
    Reading,
};

fn boot_driver() -> Option<Object> {
    let mut fs = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: valid root path and writable statfs, initialized on success.
    if unsafe { libc::statfs(c"/".as_ptr(), fs.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: successful statfs populated the structure. Bound the name to the array.
    let source = unsafe { fs.assume_init() }.f_mntfromname;
    let bytes: Vec<u8> = source
        .into_iter()
        .take_while(|c| *c != 0)
        .map(|c| c as u8)
        .collect();
    let name = CString::new(bytes.strip_prefix(b"/dev/")?).ok()?;
    let mut entry = Object::by_name(&name)?;
    loop {
        if entry.is(c"IOBlockStorageDriver") {
            return Some(entry);
        }
        entry = entry.parent()?;
    }
}

fn dictionary(value: &CFType) -> Option<&CFDictionary<CFString, CFType>> {
    let dictionary = value.downcast_ref::<CFDictionary>()?;
    // SAFETY: IOKit property dictionaries have CFString keys and CF values.
    Some(unsafe { dictionary.cast_unchecked() })
}
fn number(value: &CFType) -> Option<u64> {
    u64::try_from(value.downcast_ref::<CFNumber>()?.as_i64()?).ok()
}

#[derive(Default, Clone, Copy)]
struct Counters {
    read: Option<u64>,
    written: Option<u64>,
    // Each pair is [read, write]. Timing may be absent even when counts are readable.
    operations: [Option<u64>; 2],
    nanos: [Option<u64>; 2],
    errors: [Option<u64>; 2],
    retries: [Option<u64>; 2],
}

impl Counters {
    fn read(driver: &Object) -> Self {
        let value = driver.property("Statistics");
        let stats = value.as_deref().and_then(dictionary);
        let get = |key: &str| number(&*stats?.get(&CFString::from_str(key))?);
        Self {
            read: get("Bytes (Read)"),
            written: get("Bytes (Write)"),
            operations: [get("Operations (Read)"), get("Operations (Write)")],
            nanos: [get("Total Time (Read)"), get("Total Time (Write)")],
            errors: [get("Errors (Read)"), get("Errors (Write)")],
            retries: [get("Retries (Read)"), get("Retries (Write)")],
        }
    }

    fn interval(self, previous: Self, i: usize) -> Option<(u64, u64)> {
        let count = self.operations[i]?.checked_sub(previous.operations[i]?)?;
        let ns = self.nanos[i]?.checked_sub(previous.nanos[i]?)?;
        ((count == 0) == (ns == 0)).then_some((count, ns))
    }

    fn latency(self, previous: Self, i: usize) -> Option<f32> {
        let (count, ns) = self.interval(previous, i)?;
        (count > 0).then_some((ns as f64 / count as f64 / 1_000_000.) as f32)
    }

    fn response(self, previous: Self) -> Option<f32> {
        let mut count = 0u64;
        let mut ns = 0u64;
        for i in 0..2 {
            let (completed, duration) = self.interval(previous, i)?;
            count = count.checked_add(completed)?;
            ns = ns.checked_add(duration)?;
        }
        // Concurrent requests overlap. Summed request times are not wall-clock busy time.
        (count > 0 && ns > 0).then_some((ns as f64 / count as f64 / 1_000_000.) as f32)
    }
}

struct Drive {
    info: DiskInfo,
    media: Object,
    driver: Object,
    previous: Counters,
}
impl Drive {
    fn discover(media: Object, boot: Option<&Object>) -> Option<Self> {
        let id = media
            .property("BSD Name")?
            .downcast_ref::<CFString>()?
            .to_string();
        let unit = id.strip_prefix("disk")?;
        if unit.is_empty() || !unit.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let driver = media.parent()?;
        if !driver.is(c"IOBlockStorageDriver") {
            return None;
        }
        let capacity = media
            .property("Size")
            .and_then(|v| number(&v))
            .filter(|v| *v > 0);
        let properties = driver
            .parent()
            .and_then(|d| d.property("Device Characteristics"));
        let dict = properties.as_deref().and_then(dictionary);
        let get = |key: &str| {
            let value = dict?.get(&CFString::from_str(key))?;
            let s = value.downcast_ref::<CFString>()?.to_string();
            (!s.trim().is_empty()).then(|| s.trim().to_owned())
        };
        let model = get("Product Name");
        let kind = match get("Medium Type").as_deref() {
            Some("Solid State") => DiskKind::Ssd,
            Some("Rotational") => DiskKind::Hdd,
            _ => DiskKind::Unknown,
        };
        let info = DiskInfo {
            name: model.clone().unwrap_or_else(|| id.clone()),
            id,
            capacity: capacity.into(),
            block_bytes: media
                .property("Preferred Block Size")
                .and_then(|v| number(&v))
                .and_then(|n| u32::try_from(n).ok()),
            kind,
            model: model.into(),
            is_system: boot.is_some_and(|root| driver.same(root)),
        };
        Some(Self {
            info,
            media,
            driver,
            previous: Counters::default(),
        })
    }
    fn sample(&mut self, elapsed: Option<Duration>) -> DiskSample {
        let current = if self.media.parent().is_some_and(|p| p.same(&self.driver)) {
            Counters::read(&self.driver)
        } else {
            Counters::default()
        };
        let old = std::mem::replace(&mut self.previous, current);
        let rate = |prev, value: Option<u64>| {
            value.map_or(Reading::Unavailable, |v| {
                per_second(delta_between(prev, v), elapsed)
            })
        };
        let totals = |values: [Option<u64>; 2]| {
            values
                .iter()
                .any(Option::is_some)
                .then(|| values.map(Reading::from))
        };
        DiskSample {
            operations: Some(current.operations.map(Reading::from)),
            errors: totals(current.errors),
            retries: totals(current.retries),
            id: self.info.id.clone(),
            total_read: current.read.into(),
            total_written: current.written.into(),
            read_bps: rate(old.read, current.read),
            write_bps: rate(old.written, current.written),
            latency_ms: elapsed
                .filter(|dt| !dt.is_zero())
                .map(|_| [0, 1].map(|i| current.latency(old, i).into())),
            response_ms: elapsed
                .filter(|dt| !dt.is_zero())
                .and_then(|_| current.response(old))
                .into(),
            iops: Some(std::array::from_fn(|i| {
                rate(old.operations[i], current.operations[i])
            })),
            active_pct: Reading::Unsupported,
            in_flight: None,
            avg_queue: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Sampler(Vec<Drive>);
impl Sampler {
    pub(crate) fn discover(&mut self, disks: &mut Vec<DiskInfo>) {
        let boot = boot_driver();
        let mut drives: Vec<_> = Object::services(c"IOMedia")
            .filter_map(|m| Drive::discover(m, boot.as_ref()))
            .collect();
        drives.sort_by(|a, b| {
            b.info
                .is_system
                .cmp(&a.info.is_system)
                .then(a.info.id.cmp(&b.info.id))
        });
        for d in &mut drives {
            if let Some(old) = self.0.iter().find(|old| d.media.same(&old.media)) {
                d.previous = old.previous;
            }
        }
        self.0 = drives;
        if !self.0.is_empty() {
            *disks = self.0.iter().map(|d| d.info.clone()).collect();
        }
    }
    pub(crate) fn sample(&mut self, elapsed: Option<Duration>) -> Option<Vec<DiskSample>> {
        (!self.0.is_empty()).then(|| self.0.iter_mut().map(|d| d.sample(elapsed)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_weights_completed_requests_and_breaks_at_resets() {
        let sample = |(r, rt), (w, wt)| Counters {
            operations: [Some(r), Some(w)],
            nanos: [Some(rt), Some(wt)],
            ..Default::default()
        };
        let old = sample((30, 1_000_000), (10, 500_000));
        let now = sample((33, 4_000_000), (11, 3_500_000));
        assert_eq!(now.response(old), Some(1.5));
        assert_eq!(now.latency(old, 0), Some(1.));
        assert_eq!(now.latency(old, 1), Some(3.));
        assert_eq!(now.latency(now, 1), None);
        let reset = sample((29, 100), (11, 3_500_000));
        assert_eq!(reset.latency(old, 0), None);
        assert_eq!(reset.latency(old, 1), Some(3.));
        assert_eq!(now.response(now), None);
        assert_eq!(now.response(Counters::default()), None);
        assert_eq!(sample((29, 1_500_000), (20, 5_000_000)).response(old), None);
        assert_eq!(sample((31, 500_000), (20, 5_000_000)).response(old), None);
        assert_eq!(sample((31, 1_000_000), (10, 500_000)).response(old), None);
    }
}
