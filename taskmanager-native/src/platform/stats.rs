//! `TASKMANAGER_STATS=1`: per-sample timing of the native provider (CLAUDE.md
//! "Performance": measure first). When enabled, each `NativeProvider::sample` prints one
//! line to stderr with the wall time of every phase and the process CPU time the whole
//! sample consumed, e.g.
//!
//! ```text
//! sampler: 61.2 ms wall, 7.9 ms CPU | processes 9.8 sensors 49.0 | CPU ms: processes 5.0 sensors 2.6
//! ```
//!
//! The CPU figure is the process's CPU time (`os::process_cpu_time`) across the sample.
//! The trailing CPU breakdown uses matching start/end readings per phase.
//! In the windowed app other threads' work during those milliseconds is included.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use super::os;

/// The environment variable that turns the timing on.
pub const STATS_ENV: &str = "TASKMANAGER_STATS";

/// Whether `TASKMANAGER_STATS` asks for timing (`1`, `true`, `yes`, `on`).
pub fn stats_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Phase timer for one sample; inert when disabled.
pub struct SampleTimer {
    started: Option<(Instant, Option<Duration>)>,
    last: Option<(Instant, Option<Duration>)>,
    phases: Vec<(&'static str, Duration, Option<Duration>)>,
}

impl SampleTimer {
    /// Start timing a sample (`enabled == false`: every call is a no-op).
    pub fn start(enabled: bool) -> Self {
        let started = enabled.then(|| (Instant::now(), os::process_cpu_time()));
        Self {
            started,
            last: started,
            phases: Vec::new(),
        }
    }

    /// The phase called `name` ended now.
    pub fn mark(&mut self, name: &'static str) {
        if let Some(last) = self.last.as_mut() {
            let now = Instant::now();
            let cpu = os::process_cpu_time();
            self.phases
                .push((name, now - last.0, cpu_delta(last.1, cpu)));
            *last = (now, cpu);
        }
    }

    /// Print the line, if enabled.
    pub fn finish(self) {
        if let Some(line) = self.line() {
            eprintln!("{line}");
        }
    }

    fn line(&self) -> Option<String> {
        let (started, cpu_at_start) = self.started?;
        let wall = started.elapsed();
        let cpu = cpu_delta(cpu_at_start, os::process_cpu_time());
        Some(format_line(wall, cpu, &self.phases))
    }
}

fn cpu_delta(start: Option<Duration>, end: Option<Duration>) -> Option<Duration> {
    end?.checked_sub(start?)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// The stats line for a sample.
pub fn format_line(
    wall: Duration,
    cpu: Option<Duration>,
    phases: &[(&str, Duration, Option<Duration>)],
) -> String {
    let mut line = format!("sampler: {:.1} ms wall, ", ms(wall));
    match cpu {
        Some(cpu) => {
            let _ = write!(line, "{:.1} ms CPU |", ms(cpu));
        }
        None => line.push_str("CPU unavailable |"),
    }
    for (name, took, _) in phases {
        let _ = write!(line, " {name} {:.1}", ms(*took));
    }
    if !phases.is_empty() {
        line.push_str(" | CPU ms:");
        for (name, _, used) in phases {
            match used {
                Some(d) => {
                    let _ = write!(line, " {name} {:.1}", ms(*d));
                }
                None => {
                    let _ = write!(line, " {name} n/a");
                }
            }
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_values_turn_it_on() {
        assert!(stats_enabled(Some("1")) && stats_enabled(Some(" Yes ")));
        assert!(!stats_enabled(Some("0")) && !stats_enabled(Some("")) && !stats_enabled(None));
    }

    #[test]
    fn the_line_lists_wall_cpu_and_phases() {
        let line = format_line(
            Duration::from_micros(61_240),
            Some(Duration::from_micros(7_900)),
            &[
                (
                    "processes",
                    Duration::from_micros(9_800),
                    Some(Duration::from_micros(5000)),
                ),
                ("sensors", Duration::from_millis(49), None),
            ],
        );
        assert_eq!(
            line,
            "sampler: 61.2 ms wall, 7.9 ms CPU | processes 9.8 sensors 49.0 | CPU ms: processes 5.0 sensors n/a"
        );
        assert!(format_line(Duration::ZERO, None, &[]).contains("CPU unavailable"));
    }

    #[test]
    fn missing_or_reversed_cpu_clocks_leave_gaps() {
        let start = Some(Duration::from_millis(2));
        let end = Some(Duration::from_millis(5));
        assert_eq!(cpu_delta(start, end), Some(Duration::from_millis(3)));
        assert_eq!(cpu_delta(start, start), Some(Duration::ZERO));
        assert_eq!(cpu_delta(None, end), None);
        assert_eq!(cpu_delta(start, None), None);
        assert_eq!(cpu_delta(end, start), None);
    }

    #[test]
    fn a_disabled_timer_prints_nothing() {
        let mut timer = SampleTimer::start(false);
        timer.mark("cpu");
        assert_eq!(timer.line(), None);
        let mut timer = SampleTimer::start(true);
        timer.mark("cpu");
        assert!(timer.line().is_some_and(|l| l.contains(" cpu ")));
    }
}
