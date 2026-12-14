//! The UI owns one history. A native worker delivers snapshots to it, or the
//! seeded demo sampler updates it directly on the host's idle ticks.

use agg_gui::clock;
use std::cell::Ref;
use std::sync::Arc;
use std::time::Duration;

use super::{AppState, StatusLevel, StatusLine};
use crate::platform::demo::{demo_platform, DEFAULT_DEMO_SEED};
use crate::{MachineInfo, ProviderHealth, Reading, Sampler, Snapshot, TelemetryState};

pub(super) enum Monitor {
    Native(TelemetryState),
    Demo { sampler: Sampler, elapsed: Duration },
}

impl Monitor {
    pub(super) fn state(&self) -> &TelemetryState {
        match self {
            Self::Native(state) => state,
            Self::Demo { sampler, .. } => sampler.state(),
        }
    }

    fn status(&self, language: crate::language::Language) -> StatusLine {
        self.format_status(language, false)
    }

    fn format_status(&self, language: crate::language::Language, compact: bool) -> StatusLine {
        let spanish = language == crate::language::Language::Spanish;
        let state = self.state();
        let source = match self {
            Self::Native(_) if spanish => "Equipo",
            Self::Native(_) => "Native",
            Self::Demo { .. } => "Demo",
        };
        let (level, health) = match state.health() {
            ProviderHealth::Healthy if spanish => (StatusLevel::Healthy, "en línea"),
            ProviderHealth::Healthy => (StatusLevel::Healthy, "providers healthy"),
            ProviderHealth::Degraded(reason) => (StatusLevel::Degraded, reason.as_str()),
        };
        let count = match state.latest().map(|s| s.process_count) {
            Some(Reading::Value(1)) if spanish => "1 proceso".into(),
            Some(Reading::Value(n)) if spanish => format!("{n} procesos"),
            Some(Reading::Unsupported) if spanish => "Procesos —".into(),
            _ if spanish => "Procesos no disponibles".into(),
            Some(Reading::Value(1)) => "1 process".into(),
            Some(Reading::Value(n)) => format!("{n} processes"),
            Some(Reading::Unsupported) => "Processes —".into(),
            _ => "Processes unavailable".into(),
        };
        let separator = " · ";
        let ip = state
            .machine()
            .primary_ip
            .value()
            .map(|ip| format!("{separator}IP {ip}"))
            .unwrap_or_default();
        let generation = if compact {
            "#"
        } else if spanish {
            "Generación "
        } else {
            "Generation "
        };
        StatusLine {
            level,
            text: format!(
                "{source} {health}{separator}{count}{ip}{separator}{generation}{}",
                state.generation()
            ),
        }
    }
}

impl AppState {
    /// Leave space for the recording timer. Keep custom status messages intact.
    pub(crate) fn recording_status(&self, current: &StatusLine) -> Option<String> {
        let monitor = self.inner.monitor.borrow();
        let monitor = monitor.as_ref()?;
        let language = self.settings().language;
        (monitor.status(language) == *current).then(|| monitor.format_status(language, true).text)
    }

    pub(super) fn refresh_monitor_language(&self, old: crate::language::Language) {
        if let Some(monitor) = self.inner.monitor.borrow().as_ref() {
            if self.status() == monitor.status(old) {
                self.set_status(monitor.status(self.settings().language));
            }
        }
    }
    /// Desktop indicators follow the machine even while the window shows a recording.
    pub fn desktop_readings(&self) -> crate::ui::instruments::indicator::Readings {
        self.live_telemetry()
            .and_then(|data| {
                data.latest()
                    .map(|s| crate::ui::instruments::indicator::Readings::from_sample(s))
            })
            .unwrap_or_default()
    }
    /// Borrow the shared histories and latest readings without copying process rows.
    pub fn telemetry(&self) -> Option<Ref<'_, TelemetryState>> {
        if self.replaying() {
            return Ref::filter_map(self.inner.recorder.view.borrow(), |view| {
                view.as_ref().map(|v| &v.data)
            })
            .ok();
        }
        self.live_telemetry()
    }

    pub(crate) fn live_telemetry(&self) -> Option<Ref<'_, TelemetryState>> {
        Ref::filter_map(self.inner.monitor.borrow(), |monitor| {
            monitor.as_ref().map(Monitor::state)
        })
        .ok()
    }

    pub fn start_native(&self, machine: Arc<MachineInfo>) {
        self.set_processor_brand(machine.processor_brand());
        *self.inner.monitor.borrow_mut() = Some(Monitor::Native(
            TelemetryState::with_default_capacity(machine),
        ));
    }

    pub fn ingest(&self, snapshot: Arc<Snapshot>) {
        let mut monitor = self.inner.monitor.borrow_mut();
        let Some(monitor) = monitor.as_mut() else {
            return;
        };
        if let Monitor::Native(state) = monitor {
            if state.ingest(snapshot) {
                if let Some(sample) = monitor.state().latest() {
                    self.observe_sample(sample);
                }
                self.set_status(monitor.status(self.settings().language));
            }
        }
    }

    pub fn sampler_stopped(&self) {
        self.set_status(StatusLine {
            level: StatusLevel::Degraded,
            text: "Sampling stopped".into(),
        });
    }

    /// Open the simulated machine with one minute of activity. The first sample
    /// establishes the baselines for the subsequent rate measurements.
    pub fn start_interactive_demo(&self) {
        self.start_demo_at(60);
    }

    /// Start at the first sample for deterministic captures and cold-start tests.
    pub fn start_demo(&self) {
        self.start_demo_at(0);
    }

    fn start_demo_at(&self, seconds: u32) {
        let (provider, services) = demo_platform(DEFAULT_DEMO_SEED);
        self.set_services(Arc::new(services));
        let mut sampler = Sampler::new(Box::new(provider));
        // A browser's monotonic clock can be younger than a minute. Advance
        // only the simulation clock, keeping input and UI animation in real time.
        let origin = clock::now();
        let step = sampler.set_interval(self.settings().interval.duration());
        let intervals = (u128::from(seconds) * 1000 / step.as_millis()) as u32;
        for i in 0..intervals {
            sampler.tick(origin + step * i);
        }
        self.set_processor_brand(sampler.machine().processor_brand());
        *self.inner.monitor.borrow_mut() = Some(Monitor::Demo {
            sampler,
            elapsed: step * intervals,
        });
        self.tick_demo();
    }

    /// Re-arm on an interval change even if the next sample is not due yet.
    /// A previous wakeup can still fire, but only the sampler decides when to read.
    pub fn tick_demo(&self) {
        self.tick_recorder();
        let mut monitor = self.inner.monitor.borrow_mut();
        let Some(monitor) = monitor.as_mut() else {
            return;
        };
        if let Monitor::Demo { sampler, elapsed } = monitor {
            let interval = self.settings().interval.duration();
            let changed = interval != sampler.interval();
            if changed {
                sampler.set_interval(interval);
            }
            let sampled = sampler.tick(clock::now() + *elapsed).is_some();
            if sampled || changed {
                agg_gui::ui_thread::run_on_idle_after(
                    sampler.due_in(clock::now() + *elapsed),
                    || {},
                );
            }
            if sampled {
                if let Some(sample) = monitor.state().latest() {
                    self.observe_sample(sample);
                }
                self.set_status(monitor.status(self.settings().language));
            }
        }
    }
}
