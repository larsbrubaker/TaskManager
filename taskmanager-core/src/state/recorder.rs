//! Separate the viewed time line from the sampler. Live data continues to arrive
//! during replay. Only the immutable samples are shared between timelines.
use super::{
    diagnostics::{Diagnostics, LIMIT},
    AppState,
};
use crate::platform::inventory::{Report, Request};
use crate::{MachineInfo, Snapshot, TelemetryState};
use agg_gui::{animation, clock};
use std::{
    cell::{Cell, RefCell},
    sync::{mpsc::Receiver, Arc},
    time::Duration,
};
use web_time::Instant;

use super::trace_index::Index;
pub use super::trace_index::IndexedTrace;
pub const MAX_FRAMES: usize = LIMIT;
pub const MAX_REPORTS: usize = 256;
pub const MAX_REPORT_ROWS: usize = 100_000;
pub const MAX_ROWS: usize = 1_000_000;
#[derive(Clone)]
pub struct Trace {
    pub machine: Arc<MachineInfo>,
    pub samples: Vec<Arc<Snapshot>>,
    /// Reports received during recording, keyed by zero-based sample index.
    pub reports: Vec<(usize, Request, Arc<Report>)>,
}
pub enum FileResult {
    Opened(Box<IndexedTrace>),
    Saved,
    Cancelled,
}
pub type FileJob = Receiver<Result<FileResult, String>>;
pub type TraceFiles = fn(Option<Trace>) -> Result<FileJob, String>;

pub(super) struct Replay {
    pub data: TelemetryState,
    pub sensors: Diagnostics,
    index: usize,
}
#[derive(Default)]
pub(super) struct Recorder {
    pub view: RefCell<Option<Replay>>,
    trace: RefCell<Option<Trace>>,
    index: RefCell<Index>,
    rows: Cell<usize>,
    next: Cell<Option<Instant>>,
    rate: Cell<PlaybackRate>,
    cursor: std::rc::Rc<Cell<f64>>,
    pub files: Cell<Option<TraceFiles>>,
    pub pending: RefCell<Option<FileJob>>,
    pub message: RefCell<String>,
    pub version: Cell<u64>,
}
pub(super) fn rows(s: &Snapshot) -> usize {
    s.processes.value().map_or(0, |p| p.len())
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PlaybackRate {
    Quarter,
    Half,
    #[default]
    Normal,
    Double,
    Quad,
}

impl PlaybackRate {
    pub const ALL: [Self; 5] = [
        Self::Quarter,
        Self::Half,
        Self::Normal,
        Self::Double,
        Self::Quad,
    ];

    pub fn factor(self) -> f64 {
        [0.25, 0.5, 1., 2., 4.][self as usize]
    }

    fn step(self, trace: &Trace, i: usize) -> Duration {
        trace.samples[i]
            .taken_at
            .saturating_duration_since(trace.samples[i - 1].taken_at)
            .max(Duration::from_millis(1))
            .div_f64(self.factor())
    }
}

impl AppState {
    pub(crate) fn playback_rate(&self) -> PlaybackRate {
        self.inner.recorder.rate.get()
    }

    pub(crate) fn set_playback_rate(&self, rate: PlaybackRate) {
        let r = &self.inner.recorder;
        let old = r.rate.get();
        if old == rate {
            return;
        }
        // Resolve any overdue samples at the original rate. Rescale only the
        // unfinished part of the interval, even for unevenly spaced captures.
        self.tick_recorder();
        r.rate.set(rate);
        if let Some(due) = r.next.get() {
            let now = clock::now();
            let delay = due
                .saturating_duration_since(now)
                .mul_f64(old.factor() / rate.factor());
            r.next.set(Some(now + delay));
            animation::request_draw_after(delay);
        }
        animation::request_draw();
    }

    pub(crate) fn capture_report(&self, request: Request, report: &Report) {
        if !self.diagnostics().recording {
            return;
        }
        let mut tape = self.inner.recorder.trace.borrow_mut();
        let Some(trace) = tape.as_mut() else { return };
        let Some(sample) = trace.samples.len().checked_sub(1) else {
            return;
        };
        let count = trace
            .reports
            .iter()
            .map(|(_, _, v)| v.rows.len())
            .sum::<usize>();
        if trace.reports.len() >= MAX_REPORTS || count + report.rows.len() > MAX_REPORT_ROWS {
            self.notice("Report limit reached · telemetry recording continues".into());
            return;
        }
        trace
            .reports
            .push((sample, request, Arc::new(report.for_recording())));
    }
    pub(crate) fn recorded_report(&self, request: Request) -> Option<(usize, Arc<Report>)> {
        let cursor = self.diagnostics().cursor?;
        let tape = self.inner.recorder.trace.borrow();
        let (sample, _, report) = tape
            .as_ref()?
            .reports
            .iter()
            .rev()
            .find(|(sample, kind, _)| *kind == request && *sample <= cursor)?;
        Some((*sample, report.clone()))
    }
    pub fn set_trace_files(&self, files: TraceFiles) {
        self.inner.recorder.files.set(Some(files));
    }
    pub(crate) fn cursor_cell(&self) -> std::rc::Rc<Cell<f64>> {
        self.inner.recorder.cursor.clone()
    }
    pub(crate) fn seek(&self, position: f64) {
        self.edit_diagnostics(|d| {
            if d.cursor.is_some() {
                d.playing = false;
                d.cursor = Some((position as usize).clamp(1, d.tape.len()) - 1);
            }
        });
    }
    pub(crate) fn toggle_play(&self) {
        self.edit_diagnostics(|d| {
            d.playing = !d.playing;
            if d.playing && d.cursor == d.tape.len().checked_sub(1) {
                d.cursor = Some(0);
            }
        });
    }
    pub fn replaying(&self) -> bool {
        self.inner.recorder.view.borrow().is_some()
    }
    pub(crate) fn trace_files(&self) -> Option<(u64, bool, String)> {
        let r = &self.inner.recorder;
        r.files.get()?;
        Some((
            r.version.get(),
            r.pending.borrow().is_some(),
            r.message.borrow().clone(),
        ))
    }
    fn notice(&self, msg: String) {
        let r = &self.inner.recorder;
        *r.message.borrow_mut() = msg;
        Self::changed(&r.version);
        animation::request_draw();
    }
    pub(crate) fn trace_file(&self, save: bool) {
        let r = &self.inner.recorder;
        let Some(files) = r.files.get() else { return };
        if r.pending.borrow().is_some() || self.diagnostics().recording {
            return;
        }
        let trace = if save {
            let Some(trace) = r.trace.borrow().clone() else {
                return;
            };
            Some(trace)
        } else {
            None
        };
        match files(trace) {
            Ok(job) => {
                *r.pending.borrow_mut() = Some(job);
                self.notice(if save { "Saving…" } else { "Opening…" }.into());
            }
            Err(e) => self.notice(e),
        }
    }
    fn load_trace(&self, loaded: IndexedTrace) {
        let IndexedTrace {
            index,
            trace,
            frames,
        } = loaded;
        let r = &self.inner.recorder;
        *r.index.borrow_mut() = index;
        *r.trace.borrow_mut() = Some(trace);
        *r.view.borrow_mut() = None;
        self.edit_diagnostics(|d| {
            d.playing = false;
            d.cursor = frames.len().checked_sub(1);
            d.tape = frames;
        });
        self.notice("Recording opened".into());
    }
    pub(super) fn observe_sample(&self, s: &Arc<Snapshot>) {
        let r = &self.inner.recorder;
        let mut d = self.diagnostics();
        if d.recording {
            let n = r.rows.get() + rows(s);
            if n > MAX_ROWS {
                d.recording = false;
                d.cursor = d.tape.len().checked_sub(1);
                self.notice("Recording stopped at the process row limit".into());
            } else if let Err(e) = r.index.borrow_mut().append(s) {
                d.recording = false;
                d.cursor = d.tape.len().checked_sub(1);
                self.notice(e);
            } else if let Some(trace) = r.trace.borrow_mut().as_mut() {
                trace.samples.push(s.clone());
                r.rows.set(n);
            }
        }
        let before = d.cursor;
        d.observe(s);
        let stopped = before != d.cursor || (d.cursor.is_some() && !self.replaying());
        drop(d);
        if stopped {
            self.sync_recorder();
        }
    }
    // A trace has one machine header. Wait for any in-flight discovery
    // to publish the inventory that accompanies the next sample.
    pub(crate) fn can_toggle_recording(&self) -> bool {
        !self.system_info().refreshing.get() && self.inner.recorder.pending.borrow().is_none()
    }

    pub(crate) fn toggle_recording(&self) {
        let r = &self.inner.recorder;
        if !self.can_toggle_recording() {
            return;
        }
        if !self.diagnostics().recording {
            // Prepare the first sample before replacing a previous recording.
            let monitor = self.inner.monitor.borrow();
            let Some(live) = monitor.as_ref().map(|m| m.state()) else {
                return;
            };
            let Some(sample) = live.latest() else { return };
            let trace = Trace {
                reports: Vec::new(),
                machine: live.machine().clone(),
                samples: vec![sample.clone()],
            };
            match IndexedTrace::new(trace) {
                Ok(recording) => {
                    *r.index.borrow_mut() = recording.index;
                    r.rows.set(rows(sample));
                    *r.trace.borrow_mut() = Some(recording.trace);
                    self.notice(String::new());
                }
                Err(e) => {
                    self.notice(e);
                    return;
                }
            }
        }
        self.edit_diagnostics(Diagnostics::toggle);
    }

    pub(super) fn sync_recorder(&self) {
        let r = &self.inner.recorder;
        let d = self.diagnostics();
        let mut view = r.view.borrow_mut();
        let switching = view.is_some() != d.cursor.is_some();
        r.next.set(None);
        if let Some(index) = d.cursor {
            let tape = r.trace.borrow();
            let Some(trace) = tape.as_ref() else { return };
            if index >= trace.samples.len() {
                return;
            }
            if let Some(current) = view.as_mut().filter(|v| v.index + 1 == index) {
                current.data.ingest(trace.samples[index].clone());
                current.sensors.observe(&trace.samples[index]);
                current.index = index;
            } else if view.as_ref().is_none_or(|v| v.index != index) {
                let (data, sensors) = r.index.borrow().seek(trace, index);
                *view = Some(Replay {
                    data,
                    sensors,
                    index,
                });
            }
            // A seek presents the selected frame immediately, even a single step forward.
            if !d.playing {
                if let Some(view) = view.as_mut() {
                    view.data.sampled_at = None;
                }
            }
            r.cursor.set((index + 1) as f64);
            if d.playing && index + 1 < trace.samples.len() {
                let delay = r.rate.get().step(trace, index + 1);
                r.next.set(Some(clock::now() + delay));
                animation::request_draw_after(delay);
            }
            self.set_processor_brand(trace.machine.processor_brand());
        } else if view.take().is_some() {
            if let Some(live) = self.inner.monitor.borrow().as_ref() {
                self.set_processor_brand(live.state().machine().processor_brand());
            }
        }
        if switching {
            self.reset_browse();
            self.select_process(None);
            Self::changed(&self.inner.page_version);
        }
        Self::changed(&self.inner.status_version);
    }
    pub fn tick_recorder(&self) {
        let r = &self.inner.recorder;
        if let Some(job) = r.pending.take() {
            match job.try_recv() {
                Ok(Ok(FileResult::Opened(t))) => self.load_trace(*t),
                Ok(Ok(FileResult::Saved)) => self.notice("Recording saved".into()),
                Ok(Ok(FileResult::Cancelled)) => self.notice(String::new()),
                Ok(Err(e)) => self.notice(format!("Trace file error · {e}")),
                Err(std::sync::mpsc::TryRecvError::Empty) => *r.pending.borrow_mut() = Some(job),
                Err(_) => self.notice("Trace worker stopped".into()),
            }
        }
        let Some(mut due) = r.next.get() else { return };
        let now = clock::now();
        if now >= due {
            let mut d = self.diagnostics();
            let tape = r.trace.borrow();
            let (Some(trace), Some(mut i)) = (tape.as_ref(), d.cursor) else {
                return;
            };
            let previous = i;
            let mut start = due;
            while now >= due && i + 1 < trace.samples.len() {
                start = due;
                i += 1;
                if i + 1 < trace.samples.len() {
                    due += r.rate.get().step(trace, i + 1);
                }
            }
            d.cursor = Some(i);
            d.playing = i + 1 < trace.samples.len();
            d.version += 1;
            let more = d.playing;
            drop(d);
            self.sync_recorder();
            // Anchor consecutive samples to the playback clock, even when
            // layout runs late. Seeks and skipped frames have no transition.
            if i == previous + 1 {
                if let Some(view) = r.view.borrow_mut().as_mut() {
                    // The transport stops on arrival. Give the final slide the
                    // last recorded interval without scheduling another tick.
                    let deadline = if more {
                        due
                    } else {
                        start + r.rate.get().step(trace, i)
                    };
                    view.data.sampled_at = Some(crate::telemetry::state::SampleTime {
                        start,
                        next: Some(deadline),
                        delivery_gap: None,
                    });
                }
            }
            r.next.set(more.then_some(due));
            animation::request_draw();
        }
        if let Some(next) = r.next.get() {
            animation::request_draw_after(next.saturating_duration_since(now));
        }
    }
    pub(crate) fn replay_sensors(&self) -> Option<std::cell::Ref<'_, Diagnostics>> {
        std::cell::Ref::filter_map(self.inner.recorder.view.borrow(), |v| {
            v.as_ref().map(|r| &r.sensors)
        })
        .ok()
    }
    pub(crate) fn trace_offset(&self, index: usize) -> Option<Duration> {
        let r = self.inner.recorder.trace.borrow();
        let samples = &r.as_ref()?.samples;
        Some(
            samples
                .get(index)?
                .taken_at
                .saturating_duration_since(samples.first()?.taken_at),
        )
    }
    pub(crate) fn trace_time(&self) -> Duration {
        let d = self.diagnostics();
        self.trace_offset(d.cursor.unwrap_or_else(|| d.tape.len().saturating_sub(1)))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{telemetry::CoreSample, Reading, SeriesId};

    #[test]
    fn demo_history_matches_live_charts_without_preroll_in_a_new_recording() {
        let _clock = clock::scoped_virtual(None);
        let state = AppState::new();
        state.start_interactive_demo();
        let cpu = state
            .telemetry()
            .unwrap()
            .history()
            .get(&SeriesId::CpuTotal)
            .unwrap()
            .iter()
            .collect::<Vec<_>>();
        assert_eq!(cpu.len(), 61);
        {
            let d = state.diagnostics();
            assert_eq!(d.live_count, 61);
            assert_eq!(d.live.iter().map(|frame| frame[0]).collect::<Vec<_>>(), cpu);
            assert!(d.tape.is_empty());
        }
        state.toggle_recording();
        assert_eq!(state.diagnostics().tape.len(), 1);
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
        let d = state.diagnostics();
        assert_eq!(d.live_count, 62);
        assert_eq!(d.tape.len(), 2);
    }

    #[test]
    fn irregular_intervals_preserve_phase_across_speed_changes_and_late_ticks() {
        let _clock = clock::scoped_virtual(None);
        let state = AppState::new();
        let samples = [0, 200, 1100, 1300, 1500, 1900]
            .into_iter()
            .enumerate()
            .map(|(i, ms)| {
                let mut sample = Snapshot::new(clock::now() + Duration::from_millis(ms));
                sample.generation = i as u64 + 1;
                Arc::new(sample)
            })
            .collect();
        state.load_trace(
            IndexedTrace::new(Trace {
                machine: Arc::default(),
                samples,
                reports: Vec::new(),
            })
            .unwrap(),
        );
        state.set_playback_rate(PlaybackRate::Quarter);
        state.toggle_play();
        let advance = |ms, expected| {
            clock::advance(Duration::from_millis(ms));
            state.tick_recorder();
            assert_eq!(state.trace_time(), Duration::from_millis(expected));
        };
        advance(799, 0);
        advance(1, 200);
        advance(400, 200);
        state.set_playback_rate(PlaybackRate::Quad);
        advance(199, 200);
        advance(1, 1100);
        advance(125, 1500);
        advance(74, 1500);
        advance(1, 1900);
        assert!(!state.diagnostics().playing);
        state.set_playback_rate(PlaybackRate::Half);
        state.toggle_play();
        advance(399, 0);
        advance(1, 200);
    }

    #[test]
    fn recording_releases_icon_pixels_and_discards_live_identity_at_capture() {
        use crate::platform::inventory::{
            apps::{AppIcon, Application, Related},
            ServiceInfo, StartupItem,
        };
        let _clock = clock::scoped_virtual(None);
        let state = AppState::new();
        state.start_demo();
        state.toggle_recording();
        let icon = AppIcon::new(vec![128; AppIcon::LEN]).unwrap();
        let pixels = Arc::downgrade(icon.pixels());
        let mut report = Report::default();
        report
            .rows
            .push(["Example", "1", "User", "fixture"].map(String::from));
        report.apps.push(Application {
            identifier: "example".into(),
            icon: Some(icon),
            revision: Some([9; 32]),
            related: Some(vec![Related {
                kind: "Cache".into(),
                path: "fixture".into(),
                revision: [8; 32],
            }]),
            ..Default::default()
        });
        report.services.push(ServiceInfo {
            description: "service".into(),
            revision: Some([7; 32]),
        });
        report.startup.insert(
            "test".into(),
            StartupItem {
                enabled: true,
                editable: true,
                revision: [6; 32],
            },
        );
        state.capture_report(Request::Applications, &report);
        assert!(report.apps[0].icon.is_some());
        drop(report);
        assert!(pixels.upgrade().is_none());
        let trace = state.inner.recorder.trace.borrow();
        let copy = &trace.as_ref().unwrap().reports[0].2;
        assert_eq!(copy.apps[0].identifier, "example");
        assert!(copy.apps[0].revision.is_none());
        assert_eq!(copy.apps[0].related.as_ref().unwrap()[0].revision, [0; 32]);
        assert!(copy.services[0].revision.is_none());
        assert_eq!(copy.startup["test"].revision, [0; 32]);
    }

    #[test]
    fn long_backward_seeks_keep_windows_and_ranges_at_cursor() {
        let _clock = clock::scoped_virtual(None);
        let state = AppState::new();
        let samples = (0..MAX_FRAMES)
            .map(|i| {
                let mut s = Snapshot::new(clock::now() + Duration::from_secs(i as u64));
                s.generation = 1 + i as u64;
                s.cpu.per_cpu = vec![CoreSample::default(); 64];
                s.cpu.frequency_mhz = Reading::Value(i as f32);
                Arc::new(s)
            })
            .collect();
        state.load_trace(
            IndexedTrace::new(Trace {
                reports: Vec::new(),
                machine: Arc::default(),
                samples,
            })
            .unwrap(),
        );
        let start = std::time::Instant::now();
        for i in [3598, 3041, 2933, 2020, 1911, 830, 101, 64, 1, 3321] {
            state.seek(i as f64);
            let data = state.telemetry().unwrap();
            let history = data.history().get(&SeriesId::CpuCore(63)).unwrap();
            assert_eq!(history.len(), i.min(960));
            assert_eq!(history.total_pushed(), i as u64);
            assert_eq!(
                state.replay_sensors().unwrap().sensors["2"].range,
                Some((0., (i - 1) as f32))
            );
        }
        println!(
            "10 seeks on 3,600 samples with 64 CPU cores: {:?}",
            start.elapsed()
        );
    }
}
