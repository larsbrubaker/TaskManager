//! Cumulative page counts are independent. Lose only the affected baseline
//! on a reset or a missing field, and never bridge a failed sample.
use super::rates::delta_between;
use taskmanager_core::Reading;

#[derive(Default)]
pub(super) struct Pair([Option<u64>; 2]);
impl Pair {
    pub(super) fn sample(&mut self, now: [Option<u64>; 2]) -> [Reading<u64>; 2] {
        let previous = std::mem::replace(&mut self.0, now);
        std::array::from_fn(|i| {
            now[i].map_or(Reading::Unavailable, |v| delta_between(previous[i], v))
        })
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn linux_swap(&mut self, text: &str) -> Option<[Reading<u64>; 2]> {
        self.linux_pair(text, ["pswpin", "pswpout"])
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn linux_compression(&mut self, text: &str) -> Option<[Reading<u64>; 2]> {
        // Pages evicted into zswap are compressed. Faulting them back in
        // expands them. zswpwb is writeback to disk, a different event.
        self.linux_pair(text, ["zswpout", "zswpin"])
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(super) fn linux_faults(&mut self, text: &str) -> Option<[Reading<u64>; 2]> {
        self.linux_pair(text, ["pgfault", "pgmajfault"])
    }

    #[cfg(any(test, target_os = "linux"))]
    fn linux_pair(&mut self, text: &str, keys: [&str; 2]) -> Option<[Reading<u64>; 2]> {
        let mut counts = [None; 2];
        for line in text.lines() {
            let mut fields = line.split_ascii_whitespace();
            let Some(key) = fields.next() else { continue };
            let Some(index) = keys.iter().position(|k| *k == key) else {
                continue;
            };
            counts[index] = fields.next().and_then(|n| n.parse().ok());
        }
        let delta = self.sample(counts);
        counts.iter().any(Option::is_some).then_some(delta)
    }
}

/// Only add like-for-like fields from one meminfo read. The aggregate
/// Active and Inactive counts cannot recover a missing component.
#[cfg(any(test, target_os = "linux"))]
pub(super) fn linux_list_backing(
    fields: &std::collections::HashMap<String, u64>,
) -> Option<taskmanager_core::telemetry::PageBacking> {
    let sum = |a: &str, b: &str| fields.get(a)?.checked_add(*fields.get(b)?);
    let anonymous = sum("Active(anon)", "Inactive(anon)");
    let file = sum("Active(file)", "Inactive(file)");
    (anonymous.is_some() || file.is_some()).then_some(taskmanager_core::telemetry::PageBacking {
        anonymous: anonymous.into(),
        file_backed: file.into(),
    })
}

/// GetPerformanceInfo reports counts of pages, including the dynamic
/// commit ceiling. Fail each conversion independently on malformed data.
#[cfg(any(test, windows))]
pub(super) fn windows_memory(
    memory: &mut taskmanager_core::telemetry::MemorySample,
    page: u64,
    pages: [u64; 5],
) {
    let [commit, limit, peak, cache, wired] =
        pages.map(|n| Reading::from(n.checked_mul(page).filter(|_| page != 0)));
    memory.committed = commit;
    memory.commit_limit = Some(limit);
    memory.commit_peak = Some(peak);
    memory.cached = cache;
    memory.wired = wired;
}

/// PDH raw counters are cumulative even though their display names end
/// in "/sec". The charts count events over the actual sampling interval.
#[cfg(any(test, windows))]
#[derive(Default)]
pub(super) struct WindowsPaging {
    io: Pair,
    faults: Pair,
}

#[cfg(any(test, windows))]
impl WindowsPaging {
    pub(super) fn fill(
        &mut self,
        memory: &mut taskmanager_core::telemetry::MemorySample,
        [input, output, total, copies]: [Option<u64>; 4],
    ) {
        [memory.page_ins, memory.page_outs] = self.io.sample([input, output]);
        let faults = self.faults.sample([total, copies]);
        memory.page_faults = faults
            .iter()
            .any(Reading::is_value)
            .then_some(taskmanager_core::telemetry::PageFaults::CopyOnWrite(faults));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Reading::{Unavailable as Gap, Value as V};
    #[test]
    fn list_backing_requires_both_components_and_keeps_measured_zero() {
        use taskmanager_core::platform::parse::procfs::parse_meminfo;
        let mut fields = parse_meminfo(
            "Active: 90 kB\nInactive: 100 kB\nAnonPages: 50 kB\nCached: 60 kB\nUnevictable: 20 kB",
        );
        assert_eq!(linux_list_backing(&fields), None);
        fields.extend(parse_meminfo("Active(anon): 0 kB\nInactive(anon): 0 kB\nInactive(file): 17 kB\nActive(file): unknown"));
        let read = |fields: &std::collections::HashMap<String, u64>| {
            let pair = linux_list_backing(fields).unwrap();
            [pair.anonymous, pair.file_backed]
        };
        assert_eq!(read(&fields), [V(0), Gap]);
        fields.extend(parse_meminfo(
            "Active(file): 12 kB\nActive(anon): 5 kB\nInactive(anon): 9 kB",
        ));
        assert_eq!(read(&fields), [V(14 * 1024), V(29 * 1024)]);
        fields.insert("Active(anon)".into(), u64::MAX);
        assert_eq!(read(&fields), [Gap, V(29 * 1024)]);
    }

    #[test]
    fn linux_faults_keep_major_separate_and_drop_broken_baselines() {
        let mut pair = Pair::default();
        assert_eq!(
            pair.linux_faults("pgfault 900\npgmajfault 15"),
            Some([Gap, Gap])
        );
        assert_eq!(
            pair.linux_faults("pswpin 500\npgmajfault 17\npgfault 913"),
            Some([V(13), V(2)])
        );
        assert_eq!(
            pair.linux_faults("pgfault 10\npgmajfault 17"),
            Some([Gap, V(0)])
        );
        assert_eq!(pair.linux_faults(""), None);
        assert_eq!(
            pair.linux_faults("pgfault 900\npgmajfault 23"),
            Some([Gap, Gap])
        );
    }
    #[test]
    fn linux_compression_separates_zswap_from_disk_io_and_resets() {
        let mut pair = Pair::default();
        assert_eq!(pair.linux_compression("pswpout 45\nzswpwb 9"), None);
        assert_eq!(
            pair.linux_compression("zswpin 2\nzswpout 10"),
            Some([Gap, Gap])
        );
        assert_eq!(
            pair.linux_compression("zswpout 23\nzswpwb 90\npswpin 30\nzswpin 4"),
            Some([V(13), V(2)])
        );
        assert_eq!(
            pair.linux_compression("zswpout 23\nzswpin ?"),
            Some([V(0), Gap])
        );
        assert_eq!(
            pair.linux_compression("zswpin 7\nzswpout 1"),
            Some([Gap, Gap])
        );
        assert_eq!(pair.linux_compression(""), None);
        assert_eq!(
            pair.linux_compression("zswpin 10\nzswpout 3"),
            Some([Gap, Gap])
        );
    }
    #[test]
    fn linux_swap_counts_only_swapped_pages_and_restarts_after_gaps() {
        let mut pair = Pair::default();
        assert_eq!(pair.linux_swap("pgpgin 321\npgpgout 123"), None);
        assert_eq!(pair.linux_swap("pswpin 10\npswpout 80"), Some([Gap, Gap]));
        assert_eq!(pair.linux_swap("pswpout 80\npswpin 14"), Some([V(4), V(0)]));
        assert_eq!(pair.linux_swap("pswpout 2\npswpin 15"), Some([V(1), Gap]));
        assert_eq!(pair.linux_swap("pswpout 7\npswpin ?"), Some([Gap, V(5)]));
        assert_eq!(pair.linux_swap("pswpout 8\npswpin 20"), Some([Gap, V(1)]));
        assert_eq!(pair.linux_swap(""), None);
        assert_eq!(pair.linux_swap("pswpout 40\npswpin 55"), Some([Gap, Gap]));
    }
}

#[cfg(test)]
mod windows_tests {
    use super::*;
    use taskmanager_core::telemetry::{MemorySample, PageFaults::CopyOnWrite};
    use Reading::{Unavailable as Gap, Value as V};
    #[test]
    fn windows_commit_preserves_totals_and_handles_invalid_page_sizes() {
        let mut ram = MemorySample::default();
        windows_memory(&mut ram, 16384, [20, 40, 31, 6, 1]);
        assert_eq!(ram.committed, V(327680));
        assert_eq!(ram.commit_limit, Some(V(655360)));
        assert_eq!(ram.commit_peak, Some(V(507904)));
        assert_eq!(ram.cached, V(98304));
        assert_eq!(ram.wired, V(16384));
        windows_memory(&mut ram, 4096, [0, u64::MAX, 4, 0, 0]);
        assert_eq!(ram.committed, V(0));
        assert_eq!(ram.commit_limit, Some(Gap));
        assert_eq!(ram.commit_peak, Some(V(16384)));
        windows_memory(&mut ram, 0, [5; 5]);
        assert_eq!(ram.committed, Gap);
        assert_eq!(ram.commit_limit, Some(Gap));
        assert_eq!(ram.commit_peak, Some(Gap));
    }

    #[test]
    fn raw_memory_counts_are_interval_deltas_with_independent_gaps() {
        let mut paging = WindowsPaging::default();
        let mut tick = |counters| {
            let mut m = MemorySample::default();
            paging.fill(&mut m, counters);
            assert!(m.swap_pages.is_none() && m.compressor_pages.is_none());
            ([m.page_ins, m.page_outs], m.page_faults)
        };
        assert_eq!(
            tick([Some(41), Some(23), Some(980), Some(4)]),
            ([Gap, Gap], None)
        );
        assert_eq!(
            tick([Some(44), Some(23), Some(1000), Some(7)]),
            ([V(3), V(0)], Some(CopyOnWrite([V(20), V(3)])))
        );
        assert_eq!(
            tick([None, Some(26), Some(9), Some(8)]),
            ([Gap, V(3)], Some(CopyOnWrite([Gap, V(1)])))
        );
        assert_eq!(
            tick([Some(99), Some(28), Some(15), None]),
            ([Gap, V(2)], Some(CopyOnWrite([V(6), Gap])))
        );
        assert_eq!(tick([None; 4]), ([Gap, Gap], None));
        assert_eq!(
            tick([Some(115), Some(36), Some(29), Some(15)]),
            ([Gap, Gap], None)
        );
    }
}

#[test]
fn windows_counts_reach_the_linked_charts_without_inventing_swap() {
    use agg_gui::{clock, ui_thread, widget::find_widget_by_id, Framebuffer, GfxCtx, Label, Size};
    use taskmanager_core::{
        build_app, install_theme_and_fonts, settings::Motion, AppState, SeriesId, Snapshot,
        ThemeChoice,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_theme(ThemeChoice::Dark);
    state.edit_settings(|s| s.motion = Motion::Off);
    state.show_performance(SeriesId::MemoryUsed);
    let mut paging = WindowsPaging::default();
    let mut totals = [0; 4];
    for i in 0..61 {
        clock::advance(std::time::Duration::from_secs(1));
        let mut sample = Snapshot::new(clock::now());
        sample.generation = i + 1;
        sample.memory.total = Reading::Value(16 << 30);
        sample.memory.used = Reading::Value((6 << 30) + i * (30 << 20));
        sample.memory.available = Reading::Value((10 << 30) - i * (30 << 20));
        let gib = 1 << 18;
        let limit = if i < 30 { 18 } else { 24 };
        windows_memory(
            &mut sample.memory,
            4096,
            [9 * gib + i * 16384, limit * gib, 15 * gib, 2 * gib, gib / 2],
        );
        let burst = i % 15 == 0;
        let events = if burst {
            [1876, 452, 128965, 1451]
        } else {
            [100 + i, 0, 3000 + i * 20, 120]
        };
        for (count, n) in totals.iter_mut().zip(events) {
            *count += n;
        }
        paging.fill(&mut sample.memory, totals.map(Some));
        state.ingest(sample.into());
    }
    let mut app = build_app(&state, &install_theme_and_fonts(1.).unwrap());
    let mut fb = Framebuffer::new(1100, 900);
    app.layout(Size::new(1100., 900.));
    app.paint(&mut GfxCtx::new(&mut fb));
    for (id, text) in [
        ("Commit limit", "24.0 GB"),
        ("Peak commit", "15.0 GB"),
        ("Page ins", "In  1 876"),
        ("Page outs", "Out  452"),
        ("Faults", "Total  128 965"),
        ("COW", "COW  1 451"),
    ] {
        let shown = find_widget_by_id(app.root(), &format!("stat-{id}"))
            .and_then(|w| w.as_any())
            .and_then(|a| a.downcast_ref::<Label>())
            .unwrap();
        assert_eq!(shown.text_str(), text);
    }
    assert!(find_widget_by_id(app.root(), "commit-plot").is_some());
    for id in ["swap-plot", "compressor-plot", "stat-Major"] {
        assert!(find_widget_by_id(app.root(), id).is_none());
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_PDH_PREVIEW") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 900).unwrap(),
        )
        .unwrap();
    }
}
