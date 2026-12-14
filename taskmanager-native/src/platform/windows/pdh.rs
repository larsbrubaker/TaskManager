//! Persistent PDH queries shared by GPU, memory and storage sampling.
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Performance::*;

pub(crate) struct Query<const N: usize> {
    handle: PDH_HQUERY,
    counters: [PDH_HCOUNTER; N],
    primed: bool,
}

// SAFETY: opaque PDH handles have no thread affinity. This query exclusively
// owns every counter and is accessed through &mut Sampler on one worker.
unsafe impl<const N: usize> Send for Query<N> {}
impl<const N: usize> Drop for Query<N> {
    fn drop(&mut self) {
        // SAFETY: the query owns its counters and is closed exactly once.
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}

impl<const N: usize> Query<N> {
    pub(crate) fn new(paths: [&str; N]) -> Option<Self> {
        let mut handle = null_mut();
        // SAFETY: null data source selects real-time counters. Writable output slot.
        if unsafe { PdhOpenQueryW(null(), 0, &mut handle) } != 0 {
            return None;
        }
        let add = |path: &str| {
            let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
            let mut counter = null_mut();
            // SAFETY: the query is live and the UTF-16 path is NUL-terminated.
            if unsafe { PdhAddEnglishCounterW(handle, wide.as_ptr(), 0, &mut counter) } != 0 {
                return null_mut();
            }
            // Consume rates in their native units, independent of PerfMon's
            // display scaling. Zero is the base-ten exponent for a factor of one.
            // SAFETY: counter belongs to the live query above.
            if unsafe { PdhSetCounterScaleFactor(counter, 0) } != 0 {
                return null_mut();
            }
            counter
        };
        Some(Self {
            handle,
            counters: paths.map(add),
            primed: false,
        })
    }

    pub(crate) fn primed(&self) -> bool {
        self.primed
    }
    pub(crate) fn collect(&mut self) -> bool {
        // SAFETY: sole access to the live query and its counters.
        let success = unsafe { PdhCollectQueryData(self.handle) } == 0;
        let ready = self.primed && success;
        self.primed = success;
        ready
    }

    /// Read a cumulative counter without converting its delta to a rate.
    /// The first successful collection already provides a usable baseline.
    pub(crate) fn raw_total(&self, index: usize) -> Option<u64> {
        let counter = self.counters[index];
        if !self.primed || counter.is_null() {
            return None;
        }
        let mut raw = PDH_RAW_COUNTER::default();
        // SAFETY: the query owns the live counter. The type output is optional
        // and raw is writable for the entire call.
        let code = unsafe { PdhGetRawCounterValue(counter, null_mut(), &mut raw) };
        if code != 0 || !matches!(raw.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
            return None;
        }
        raw.FirstValue.try_into().ok()
    }

    pub(crate) fn rows(&self, index: usize) -> Vec<(String, f64)> {
        let counter = self.counters[index];
        let Some(buffer) = Buffer::read(counter, |size, count, start| {
            // SAFETY: Buffer supplies a probe or an aligned allocation of size bytes.
            unsafe {
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, size, count, start.cast())
            }
        }) else {
            return vec![];
        };
        // SAFETY: the successful formatted call produced these items.
        unsafe { buffer.items::<PDH_FMT_COUNTERVALUE_ITEM_W>() }
            .iter()
            .filter_map(|item| {
                let name = buffer.name(item.szName, item.FmtValue.CStatus)?;
                // SAFETY: PDH_FMT_DOUBLE selects this field.
                Some((name, unsafe { item.FmtValue.Anonymous.doubleValue }))
            })
            .collect()
    }

    pub(crate) fn totals(&self, index: usize) -> Vec<(String, u64)> {
        let counter = self.counters[index];
        let Some(buffer) = Buffer::read(counter, |size, count, start| {
            // SAFETY: same allocation contract as the formatted query.
            unsafe { PdhGetRawCounterArrayW(counter, size, count, start.cast()) }
        }) else {
            return vec![];
        };
        // SAFETY: the successful raw call produced these items.
        unsafe { buffer.items::<PDH_RAW_COUNTER_ITEM_W>() }
            .iter()
            .filter_map(|item| {
                let name = buffer.name(item.szName, item.RawValue.CStatus)?;
                Some((name, item.RawValue.FirstValue.try_into().ok()?))
            })
            .collect()
    }
}

struct Buffer {
    data: Vec<u64>,
    count: usize,
}
impl Buffer {
    fn read(
        counter: PDH_HCOUNTER,
        get: impl Fn(&mut u32, &mut u32, *mut u64) -> u32,
    ) -> Option<Self> {
        if counter.is_null() {
            return None;
        }
        // Re-probe when instances appear between sizing and collection.
        for _ in 0..3 {
            let (mut size, mut count) = (0, 0);
            if get(&mut size, &mut count, null_mut()) != PDH_MORE_DATA
                || size == 0
                || size > 64 * 1024 * 1024
            {
                return None;
            }
            let mut data = vec![0u64; (size as usize).div_ceil(8)];
            match get(&mut size, &mut count, data.as_mut_ptr()) {
                PDH_MORE_DATA => continue,
                0 => {
                    return Some(Self {
                        data,
                        count: count as usize,
                    })
                }
                _ => return None,
            }
        }
        None
    }
    unsafe fn items<T>(&self) -> &[T] {
        if self.count > self.data.len() * 8 / size_of::<T>() || align_of::<T>() > align_of::<u64>()
        {
            return &[];
        }
        // SAFETY: caller matches T to PDH's output type, bounds and alignment checked above.
        unsafe { std::slice::from_raw_parts(self.data.as_ptr().cast(), self.count) }
    }
    fn name(&self, ptr: *mut u16, status: u32) -> Option<String> {
        if !matches!(status, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
            return None;
        }
        let offset = (ptr as usize).checked_sub(self.data.as_ptr() as usize)?;
        let bytes = self.data.len() * 8;
        if offset >= bytes || offset % 2 != 0 {
            return None;
        }
        // SAFETY: bounded UTF-16 slice in this initialized allocation.
        let name = unsafe {
            std::slice::from_raw_parts(
                self.data.as_ptr().cast::<u16>().add(offset / 2),
                (bytes - offset) / 2,
            )
        };
        let end = name.iter().position(|v| *v == 0)?;
        String::from_utf16(&name[..end]).ok()
    }
}
