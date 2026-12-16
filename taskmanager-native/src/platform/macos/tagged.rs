//! Mach VM revision 3 separates tagged pages in RAM from those in the compressor.
use taskmanager_core::telemetry::TaggedPages;

pub(super) fn read(stats: &libc::vm_statistics64, count: u32, page: u64) -> Option<TaggedPages> {
    // The output buffer is zeroed before a possibly shorter OS reply.
    // Require both counters and evidence of an actual tag storage region.
    let end =
        std::mem::offset_of!(libc::vm_statistics64, compressed_tagged_pages) + size_of::<u64>();
    if (count as usize) * size_of::<libc::integer_t>() < end || stats.total_tag_storage_pages == 0 {
        return None;
    }
    Some(TaggedPages {
        resident: stats.resident_tagged_pages.checked_mul(page).into(),
        compressed: stats.compressed_tagged_pages.checked_mul(page).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use taskmanager_core::Reading::{Unavailable, Value};

    #[test]
    fn tagged_counts_require_complete_supported_replies_and_preserve_zero() {
        // SAFETY: Mach's VM statistics consist entirely of integers.
        let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let count = libc::HOST_VM_INFO64_COUNT;
        assert_eq!(read(&stats, count, 4096), None);
        stats.total_tag_storage_pages = 16;
        stats.resident_tagged_pages = 37;
        let short = std::mem::offset_of!(libc::vm_statistics64, compressed_tagged_pages)
            / size_of::<libc::integer_t>();
        assert_eq!(read(&stats, short as u32, 4096), None);
        let pages = read(&stats, count, 4096).unwrap();
        assert_eq!(pages.resident, Value(37 * 4096));
        assert_eq!(pages.compressed, Value(0));
        stats.resident_tagged_pages = u64::MAX;
        stats.compressed_tagged_pages = 9;
        let pages = read(&stats, count, 16384).unwrap();
        assert_eq!(pages.resident, Unavailable);
        assert_eq!(pages.compressed, Value(9 * 16384));
    }
}
