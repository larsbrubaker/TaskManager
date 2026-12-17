//! The native provider (including initial OS discovery) stays off the UI thread.
//! A bounded channel applies backpressure while the window is blocked. Dropping
//! the host disconnects both channels, releasing a blocked send or timed wait.

use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Instant;
use taskmanager_core::{settings::SampleInterval, AppState, MachineInfo, SampleProducer, Snapshot};

struct Update {
    machine: Option<Arc<MachineInfo>>,
    services: Option<crate::platform::NativeServices>,
    snapshot: Arc<Snapshot>,
}

enum Command {
    Refresh,
    Interval(SampleInterval),
}

pub struct Worker {
    updates: mpsc::Receiver<Update>,
    commands: mpsc::Sender<Command>,
    interval: SampleInterval,
}

impl Worker {
    pub fn start(interval: SampleInterval) -> std::io::Result<Self> {
        let (send, updates) = mpsc::sync_channel(2);
        let (commands, receive) = mpsc::channel();
        let queue = agg_gui::ui_thread::current_queue();
        thread::Builder::new()
            .name("taskmanager-sampler".into())
            .spawn(move || {
                let (provider, services) = crate::platform::native_platform();
                let mut producer = SampleProducer::new(Box::new(provider));
                producer.set_interval(interval.duration());
                let mut machine = Some(producer.machine_info());
                let mut services = Some(services);
                loop {
                    if let Some(snapshot) = producer.tick(Instant::now()) {
                        if send
                            .send(Update {
                                machine: machine.take(),
                                services: services.take(),
                                snapshot,
                            })
                            .is_err()
                        {
                            break;
                        }
                        queue.signal_async_state_change();
                    }
                    match receive.recv_timeout(producer.due_in(Instant::now())) {
                        Ok(Command::Refresh) => machine = Some(producer.machine_info()),
                        Ok(Command::Interval(next)) => {
                            producer.set_interval(next.duration());
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })?;
        Ok(Self {
            updates,
            commands,
            interval,
        })
    }

    /// A sampler wake invalidates layout. Consume its readings before widgets
    /// rebuild, so the wake itself can show the fresh sample. A paint-only
    /// frame must keep the values used for its existing layout.
    pub fn before_frame(&mut self, state: &AppState, needs_layout: bool) {
        if needs_layout {
            self.drain(state);
        }
    }

    pub fn drain(&mut self, state: &AppState) {
        // Wake the sleeping worker immediately. Keep the producer, history and
        // previous provider counters intact when changing the next deadline.
        let next = state.settings().interval;
        if next != self.interval && self.commands.send(Command::Interval(next)).is_ok() {
            self.interval = next;
        }
        if state.take_machine_request() && self.commands.send(Command::Refresh).is_err() {
            state.finish_machine_reload(None);
        }
        loop {
            match self.updates.try_recv() {
                Ok(update) => {
                    if let Some(machine) = update.machine {
                        if let Some(services) = update.services {
                            state.set_services(Arc::new(services));
                            state.start_native(machine);
                        } else {
                            state.finish_machine_reload(Some(machine));
                        }
                    }
                    state.ingest(update.snapshot);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.finish_machine_reload(None);
                    state.sampler_stopped();
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn queued_sample_reaches_the_first_layout_after_wake() {
        let state = AppState::new();
        let source = AppState::new();
        source.start_demo();
        let data = source.telemetry().unwrap();
        state.start_native(data.machine().clone());
        let (send, updates) = mpsc::sync_channel(1);
        let (commands, _receive) = mpsc::channel();
        let mut worker = Worker {
            updates,
            commands,
            interval: state.settings().interval,
        };
        send.send(Update {
            machine: None,
            services: None,
            snapshot: data.latest().unwrap().clone(),
        })
        .unwrap();
        worker.before_frame(&state, false);
        assert_eq!(state.telemetry().unwrap().generation(), 0);
        worker.before_frame(&state, true);
        assert_eq!(state.telemetry().unwrap().generation(), 1);
        worker.drain(&state);
        assert_eq!(state.telemetry().unwrap().history().samples_recorded(), 1);
    }

    #[test]
    fn native_worker_delivers_machine_and_successive_samples() {
        let state = AppState::new();
        state.edit_settings(|p| p.interval = SampleInterval::Five);
        let mut worker = Worker::start(state.settings().interval).expect("spawn sampler");
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut original = None;
        loop {
            worker.drain(&state);
            if let Some(data) = state.telemetry() {
                if original.is_none() {
                    original = Some(data.machine().clone());
                    drop(data);
                    state.edit_settings(|p| p.interval = SampleInterval::Half);
                    state.reload_machine();
                } else if data.generation() >= 2
                    && original
                        .as_ref()
                        .is_some_and(|old| !Arc::ptr_eq(old, data.machine()))
                {
                    assert_eq!(worker.interval, SampleInterval::Half);
                    if std::env::var_os("TASKMANAGER_CHECK_INTERVAL").is_some() {
                        let gap = data.latest().unwrap().elapsed;
                        eprintln!("Native interval after changing 5 s to 500 ms = {gap:?}");
                        assert!(
                            (Duration::from_millis(450)..Duration::from_millis(900)).contains(&gap)
                        );
                    }
                    assert!(data.machine().cpu.logical_cores > 0);
                    assert!(data.history().samples_recorded() >= 2);
                    assert!(state.status().text.starts_with("Native"));
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "no native updates: {:?}",
                state.status()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}
