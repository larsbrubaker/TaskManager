//! Native CPU, GPU, disk and download passes run on workers. The portable CPU and copy tests time
//! short batches, yielding between measurements so the user can stop a run.
mod download;
mod history;
mod rail;
use super::{performance::fixed, *};
use crate::platform::benchmark::{
    BenchmarkJob, CpuKernel, DiskPattern, DownloadJob, BLOCK, STEPS as BATCHES,
};
use crate::ui::instruments::{Display, Gauge, Needle};
use crate::ui::SecondaryButton as _;
use agg_gui::{Button, Rebuilder};
use std::{
    cell::{Cell, RefCell},
    hint::black_box,
    rc::Rc,
    time::Duration,
};
use web_time::Instant;

const SCORE_TESTS: usize = 3;
const GPU: usize = 5;
const INTERNET: usize = 6;
const NAMES: [&str; 7] = [
    "Integer",
    "Memory copy",
    "Floating point",
    "Disk sequential",
    "Disk random",
    "GPU",
    "Internet",
];
fn unit(f: &Fonts, kind: usize) -> &'static str {
    f.language.text(UNITS[kind])
}
const UNITS: [&str; 7] = [
    "M iterations/s",
    "GB/s",
    "M iterations/s",
    "MB/s",
    "MB/s",
    "G iterations/s",
    "Mbps",
];
fn disk_pattern(mode: usize) -> Option<DiskPattern> {
    match mode {
        3 => Some(DiskPattern::Sequential),
        4 => Some(DiskPattern::Random),
        _ => None,
    }
}
// v1 weights the three sustained, single-thread rates equally. The reference
// rates are fixed units of scale, independent of host and session history.
fn points([integer, memory, float]: [f64; 3]) -> f64 {
    1000. * ((integer / 100.) * (memory / 10.) * (float / 100.)).cbrt()
}

#[derive(Default)]
struct Run {
    mode: usize,
    review: Option<usize>,
    suite: Option<[f64; 3]>,
    running: bool,
    stopped: bool,
    seconds: f64,
    work: u64,
    completed: usize,
    average: Option<f64>,
    second: Option<f64>,
    workers: usize,
    error: Option<String>,
    waiting_since: Option<Instant>,
    download_fraction: Option<f64>,
    download: Option<DownloadJob>,
    source: Option<String>,
    job: Option<BenchmarkJob>,
    positions: [Needle; 2],
    progress: Needle,
    scales: [Cell<f64>; 2],
    src: Vec<u8>,
    dest: Vec<u8>,
    next: Option<Instant>,
}
impl Run {
    fn fraction(&self) -> f64 {
        let current = self.completed as f64 / BATCHES as f64;
        if self.suite.is_some() {
            (self.mode as f64 + current) / SCORE_TESTS as f64
        } else {
            self.download_fraction.unwrap_or(current)
        }
    }

    fn kernel(&self) -> Option<CpuKernel> {
        match self.mode {
            0 => Some(CpuKernel::Integer),
            2 => Some(CpuKernel::Float),
            _ => None,
        }
    }

    fn status(&self) -> &'static str {
        if self.error.is_some() {
            "Failed"
        } else if self.running {
            "Measuring"
        } else if self.completed == BATCHES {
            "Complete"
        } else if !self.stopped {
            "Ready"
        } else {
            "Stopped"
        }
    }

    fn start(&mut self, state: &AppState) {
        *self = Self {
            mode: self.mode,
            running: true,
            ..Default::default()
        };
        if self.mode == GPU {
            self.waiting_since = Some(agg_gui::clock::now());
            match state
                .gpu_job()
                .ok_or_else(|| "GPU test unavailable".to_owned())
                .and_then(|start| start())
            {
                Ok(job) => self.job = Some(job),
                Err(e) => self.fail(e),
            }
        } else if let Some(pattern) = disk_pattern(self.mode) {
            match state
                .disk_job()
                .ok_or_else(|| "Disk test unavailable".to_owned())
                .and_then(|start| start(pattern))
            {
                Ok(job) => self.job = Some(job),
                Err(e) => self.fail(e),
            }
        } else if self.mode == 1 {
            self.src = vec![0x5a; 1024 * 1024];
            self.dest = vec![0; self.src.len()];
        } else if let (Some(start), Some(kernel)) = (state.cpu_job(), self.kernel()) {
            match start(kernel) {
                Ok(job) => self.job = Some(job),
                Err(e) => self.fail(e),
            }
        }
    }
    fn stop(&mut self) {
        self.running = false;
        self.stopped = self.completed < BATCHES;
        self.waiting_since = None;
        self.download = None;
        self.job = None;
    }
    fn fail(&mut self, error: String) {
        self.stop();
        self.error = Some(error);
    }
    fn drain(&mut self) {
        use std::sync::mpsc::TryRecvError;
        while let Some(job) = &self.job {
            match job.try_recv() {
                Ok(Ok(sample)) => {
                    self.waiting_since = None;
                    self.source = sample.adapter;
                    self.average = Some(sample.first);
                    self.second = sample.second;
                    self.completed = sample.completed;
                    self.workers = sample.workers;
                    if self.completed == BATCHES {
                        self.stop();
                    }
                }
                Ok(Err(e)) => self.fail(e),
                Err(TryRecvError::Disconnected) => self.fail("Benchmark worker stopped".into()),
                Err(TryRecvError::Empty) => break,
            }
        }
    }
    fn batch(&mut self) {
        let start = Instant::now();
        let mut work = 0;
        let mut chain = self.kernel().map(|kernel| kernel.seed(0));
        loop {
            if let Some(chain) = &mut chain {
                chain.step();
                work += BLOCK;
            } else {
                black_box(&mut self.dest).copy_from_slice(black_box(&self.src));
                black_box(&self.dest);
                work += self.src.len() as u64;
            }
            if start.elapsed() >= Duration::from_millis(2) {
                break;
            }
        }
        let seconds = start.elapsed().as_secs_f64();
        self.work += work;
        self.seconds += seconds;
        let divisor = if self.kernel().is_some() { 1e6 } else { 1e9 };
        self.average = Some(self.work as f64 / self.seconds / divisor);
        let rate = work as f64 / seconds / divisor;
        self.second = Some(self.second.map_or(rate, |v| v.max(rate)));
        self.completed += 1;
        self.running = self.completed < BATCHES;
        self.next = Some(agg_gui::clock::now() + Duration::from_millis(16));
    }
}
#[derive(Default)]
struct Session {
    page: u64,
    shown: Cell<Option<usize>>,
    fade: navigation::Reveal,
    reset: Cell<u64>,
    slide: Rc<RefCell<super::navigation::Slide>>,
    offset: Rc<Cell<f64>>,
    sample: Cell<u64>,
    url: RefCell<String>,
    run: RefCell<Run>,
    prior: RefCell<Option<Run>>,
    version: Cell<u64>,
}
impl Session {
    fn changed(&self) {
        self.version.set(self.version.get() + 1);
        agg_gui::animation::request_draw();
    }
    fn poll(&self, state: &AppState) -> u64 {
        let mut r = self.run.borrow_mut();
        let reset = state.benchmark_reset_version();
        if self.reset.replace(reset) != reset {
            self.prior.take();
            // Drop the worker before looking at any queued completion.
            *r = Run {
                mode: r.mode,
                ..Default::default()
            };
            self.changed();
        }
        if r.running {
            let previous = (r.completed, r.work);
            if r.download.is_some() {
                r.drain_download();
            } else if r.job.is_some() {
                r.drain();
            } else if r.next.is_none_or(|at| agg_gui::clock::now() >= at) {
                r.batch();
            }
            if previous != (r.completed, r.work) || r.error.is_some() {
                self.sample.set(self.sample.get() + 1);
                if !r.running {
                    self.changed();
                }
                if r.completed == BATCHES {
                    self.offset.set(0.);
                    if let (Some(avg), Some(other)) = (r.average, r.second) {
                        let mut d = state.diagnostics();
                        d.scores
                            .push_front(crate::state::diagnostics::BenchmarkResult {
                                kind: r.mode,
                                value: avg,
                                other,
                                workers: r.workers,
                                source: r.source.clone(),
                            });
                        d.scores.truncate(20);
                        if let Some(mut rates) = r.suite.take() {
                            rates[r.mode] = avg;
                            if r.mode + 1 == SCORE_TESTS {
                                if rates.iter().all(|n| n.is_finite() && *n > 0.) {
                                    d.last_suite = Some(rates);
                                } else {
                                    r.fail("No usable measurements for this score".into());
                                }
                            } else {
                                r.mode += 1;
                                let progress = r.progress.clone();
                                r.start(state);
                                r.progress = progress;
                                r.suite = Some(rates);
                            }
                        }
                    }
                }
            }
            if r.running {
                agg_gui::animation::request_draw_after(Duration::from_millis(16));
            }
        }
        self.version.get()
    }
}
// Keep the worker and dial positions above the appearance rebuilder.
// A page change (including a round trip between frames) ends the visit.
// The window owns this slot so closing it drops the worker too.
#[derive(Default, Clone)]
pub(in crate::ui) struct Visit(Rc<RefCell<Option<Rc<Session>>>>);

impl Visit {
    pub(in crate::ui) fn sync(&self, state: &AppState) {
        let mut slot = self.0.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|session| session.page != state.page_version())
        {
            *slot = None;
        }
    }

    pub(in crate::ui) fn build(&self, state: &AppState, fonts: &Fonts) -> View {
        let session = self
            .0
            .borrow_mut()
            .get_or_insert_with(|| {
                Rc::new(Session {
                    page: state.page_version(),
                    reset: Cell::new(state.benchmark_reset_version()),
                    ..Default::default()
                })
            })
            .clone();
        view(state, fonts, session)
    }
}

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    Visit::default().build(state, fonts)
}

fn view(state: &AppState, fonts: &Fonts, session: Rc<Session>) -> View {
    let (key, s, view, f) = (session.clone(), state.clone(), state.clone(), fonts.clone());
    Box::new(
        Rebuilder::new(
            move || key.poll(&s).wrapping_add(s.settings_version()),
            move || render(&view, &f, &session),
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH),
    )
}
fn render(state: &AppState, f: &Fonts, session: &Rc<Session>) -> View {
    let (key, s, f2, show) = (session.clone(), state.clone(), f.clone(), session.clone());
    let instruments = Rebuilder::new(move || key.sample.get(), move || chart(&s, &f2, &show))
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH);
    let right = column()
        .add_flex(Box::new(instruments), 2.75)
        .add_flex(history::build(state, f, session), 1.);
    Box::new(
        row()
            .with_v_anchor(VAnchor::STRETCH)
            .with_padding(14.)
            .add(rail::build(state, f, session))
            .add_flex(Box::new(right), 1.),
    )
}
fn channel(mode: usize) -> Channel {
    match mode {
        INTERNET => Channel::Network,
        GPU => Channel::Gpu,
        3 | 4 => Channel::Disk,
        1 => Channel::Memory,
        _ => Channel::Cpu,
    }
}
fn chart(state: &AppState, f: &Fonts, session: &Rc<Session>) -> View {
    let r = session.run.borrow();
    let mode = r.mode;
    let pattern = disk_pattern(mode);
    let channel = channel(mode);
    let b = session.clone();
    let start_state = state.clone();
    let detail = if r.running && r.suite.is_some() {
        format!(
            "{} {} {} {}",
            f.tr("Test"),
            mode + 1,
            f.tr("of"),
            SCORE_TESTS
        )
    } else {
        f.tr("This device").to_owned()
    };
    let action = if r.running {
        "Stop"
    } else if r.review.is_some() {
        "Back"
    } else {
        "Start"
    };
    let button = Button::new(f.tr(action), f.ui.clone())
        .with_name("bench-start")
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .on_click(move || {
            let mut r = b.run.borrow_mut();
            if r.running {
                r.stop();
            } else if r.review.is_some() {
                *r = b.prior.take().unwrap_or_default();
            } else if r.mode == INTERNET {
                r.start_download(&start_state, &b.url.borrow());
            } else {
                r.start(&start_state);
            }
            b.changed();
        });
    let native = r.kernel().is_some()
        && (r.workers > 0 || (r.review.is_none() && state.cpu_job().is_some()));
    let status = if r.review.is_some() {
        "Review"
    } else if mode == INTERNET && r.running {
        if r.work == 0 {
            "Connecting"
        } else {
            "Downloading"
        }
    } else if mode == GPU && r.running && r.completed == 0 {
        "Preparing"
    } else if r.running && pattern.is_some() {
        if r.completed < BATCHES / 2 {
            "Writing"
        } else {
            "Reading"
        }
    } else {
        r.status()
    };
    let score = if pattern.is_some() {
        match (r.average, r.second) {
            (Some(write), Some(read)) => format!(
                "{} {write:.2}   ·   {} {read:.2} MB/s",
                f.tr("Write"),
                f.tr("Read")
            ),
            (Some(write), None) => format!("{} {write:.2} MB/s", f.tr("Write")),
            _ => "—".to_owned(),
        }
    } else {
        r.average
            .map_or_else(|| "—".to_owned(), |v| format!("{v:.2} {}", unit(f, mode)))
    };
    let header = row()
        .add_flex(
            Box::new(
                label(
                    f,
                    f.tr(if mode == INTERNET {
                        "Internet download"
                    } else if mode == GPU {
                        "GPU compute"
                    } else if pattern.is_some() {
                        "Disk benchmark"
                    } else if r.kernel().is_some() {
                        "CPU benchmark"
                    } else {
                        "Memory benchmark"
                    }),
                    22.,
                )
                .with_strong(true),
            ),
            1.,
        )
        .add(Box::new(
            label(f, detail, 15.)
                .with_dim(true)
                .with_name("bench-phase"),
        ));
    let controls = row()
        .with_gap(6.)
        .with_v_anchor(VAnchor::STRETCH)
        .add(Box::new(
            label(f, f.tr(status), 15.).with_name("bench-status"),
        ))
        .add_flex(
            Box::new(
                readout(f, state.settings(), &score, 12.5)
                    .with_color(ink(channel))
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(score)
                    .with_name("bench-rate"),
            ),
            1.,
        )
        .add(Box::new(
            agg_gui::SizedBox::new()
                .with_width(82.)
                .with_height(32.)
                .with_child(Box::new(button)),
        ));
    let caption = if r.review.is_some() && mode == INTERNET {
        r.source.clone().unwrap_or_default()
    } else if mode == INTERNET {
        r.download_caption(f)
    } else if mode == GPU {
        let name = r.source.as_deref().unwrap_or(f.tr("Hardware GPU"));
        format!(
            "{name} · {}",
            f.tr("32-bit integer mix · includes submission and verified readback")
        )
    } else if let Some(pattern) = pattern {
        let size = match pattern {
            DiskPattern::Sequential => "1 MiB sequential",
            DiskPattern::Random => "4 KiB random",
        };
        format!(
            "{} · {}",
            f.tr(size),
            f.tr("32 MiB temporary file · writes synced each MiB · reads may be cached")
        )
    } else if let Some(kernel) = r.kernel() {
        let workload = match kernel {
            CpuKernel::Integer => "64-bit integer mix",
            CpuKernel::Float => "Double-precision logistic map",
        };
        let passes = match (native, r.workers) {
            (false, _) => "one thread · peak is the fastest batch".into(),
            (true, 1) => "two single-thread passes".into(),
            (true, 0) => "one thread then a parallel pass".into(),
            (true, n) if f.language == crate::language::Language::Spanish => {
                format!("un hilo y después {n} en paralelo")
            }
            (true, n) => format!("one thread then {n} parallel workers"),
        };
        format!("{} · {}", f.tr(workload), f.tr(&passes))
    } else {
        f.tr("1 MiB buffer copy · peak is the fastest batch · cache effects included")
            .into()
    };
    let caption = r.error.as_deref().map_or(caption.as_str(), |e| f.tr(e));
    let names = if mode == INTERNET {
        ["AVERAGE", "PEAK"]
    } else if pattern.is_some() {
        ["WRITE", "READ"]
    } else if native && r.workers == 1 {
        ["FIRST PASS", "SECOND PASS"]
    } else if native {
        ["SINGLE THREAD", "MULTI THREAD"]
    } else {
        ["AVERAGE", "PEAK BATCH"]
    };
    let mut dials = row()
        .with_name("bench-dials")
        .with_v_anchor(VAnchor::STRETCH);
    for (i, name) in names.into_iter().enumerate() {
        let value = if i == 0 { r.average } else { r.second };
        let base = if mode == INTERNET {
            100.
        } else if mode == GPU {
            200.
        } else if pattern == Some(DiskPattern::Sequential) {
            if i == 0 {
                5000.
            } else {
                20000.
            }
        } else if mode == 1 {
            100.
        } else if native && i == 1 {
            1000. * r.workers.max(1) as f64
        } else {
            1000.
        };
        // Keep tick labels stable if a live rate crosses a boundary repeatedly.
        let mut scale = r.scales[i].get().max(base);
        // These pairs shows two rates for the same workload. Keep the
        // tick marks aligned even when only the peak crosses the next range.
        let limit = if mode == GPU || mode == INTERNET {
            r.second.into_iter().chain(r.average).max_by(f64::total_cmp)
        } else {
            value
        };
        while limit.is_some_and(|v| v.is_finite() && v > scale) {
            scale *= 2.;
        }
        r.scales[i].set(scale);
        let mut dial_fonts = f.clone();
        dial_fonts.ui = f.display(state.settings());
        let gauge = Gauge::new(
            &dial_fonts,
            f.tr(name),
            unit(f, mode),
            value,
            scale,
            r.positions[i].clone(),
            state.settings().motion,
        );
        dials = dials.add_flex(Box::new(gauge), 1.);
    }
    let changed = session
        .shown
        .replace(Some(mode))
        .is_some_and(|old| old != mode);
    let dials = session
        .fade
        .wrap(changed, state.settings().motion, Box::new(dials));
    let mut panel = column().with_gap(6.).add(Box::new(header));
    if mode == INTERNET && r.review.is_none() {
        panel = panel.add(download::address(session, f, &r));
    }
    let progress = if let Some(start) = r.waiting_since {
        Display::channel_activity(channel, start, state.settings().motion)
    } else {
        Display::progress(
            channel,
            r.fraction(),
            r.progress.clone(),
            state.settings().motion,
        )
    };
    card(
        panel
            .add_flex(dials, 1.)
            .add(Box::new(
                label(f, caption, 13.)
                    .with_wrap(r.error.is_none() && mode != INTERNET && mode != GPU)
                    .with_name("bench-description")
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_dim(true)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(caption),
            ))
            .add(Box::new(progress))
            .add(fixed(32., Box::new(controls))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::benchmark::Progress;

    #[test]
    fn score_progress_is_continuous_between_workloads() {
        let mut run = Run {
            suite: Some([0.; 3]),
            ..Default::default()
        };
        let mut previous = 0.;
        for mode in 0..SCORE_TESTS {
            run.mode = mode;
            run.completed = 0;
            assert_eq!(run.fraction(), previous);
            run.completed = BATCHES;
            assert!(run.fraction() > previous);
            previous = run.fraction();
        }
        assert_eq!(previous, 1.);
    }

    #[test]
    fn composite_uses_fixed_reference_rates_and_equal_weight() {
        assert_eq!(points([100., 10., 100.]), 1000.);
        assert_eq!(points([800., 10., 100.]), 2000.);
        assert_eq!(points([100., 80., 100.]), 2000.);
        assert_eq!(points([100., 10., 800.]), 2000.);
    }

    #[test]
    fn early_stop_disconnects_worker_and_restart_clears_status() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut run = Run {
            running: true,
            job: Some(rx),
            ..Default::default()
        };
        run.stop();
        assert_eq!(run.status(), "Stopped");
        assert!(tx.send(Err("late failure".into())).is_err());
        let state = AppState::new();
        state.set_cpu_job(|_| Err("unavailable".into()));
        run.start(&state);
        assert_eq!(run.status(), "Failed");
        run.start(&AppState::new());
        assert_eq!(run.status(), "Measuring");
    }

    #[test]
    fn queued_samples_finish_once_even_after_sender_exits() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut run = Run {
            running: true,
            job: Some(rx),
            ..Default::default()
        };
        for completed in [1, BATCHES] {
            tx.send(Ok(Progress {
                adapter: None,
                completed,
                workers: 2,
                first: 25.,
                second: (completed == BATCHES).then_some(45.),
            }))
            .unwrap();
        }
        drop(tx);
        run.drain();
        assert_eq!(run.status(), "Complete");
        assert_eq!(run.second, Some(45.));
        assert!(run.job.is_none());
    }
}
