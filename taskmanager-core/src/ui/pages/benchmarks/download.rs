//! The URL belongs to this page visit. Only a host and throughput appear
//! in history, and a running transfer never rebuilds an editable field.
use super::*;
use crate::format::format_bytes;

impl Run {
    pub(super) fn start_download(&mut self, state: &AppState, input: &str) {
        *self = Self {
            mode: INTERNET,
            ..Default::default()
        };
        let Some(start) = state.download_job() else {
            return self.fail("Download test unavailable".into());
        };
        if input.trim().is_empty() {
            return self.fail("Enter a direct HTTP or HTTPS file URL".into());
        }
        match start(input.trim()) {
            Ok(job) => {
                self.running = true;
                self.waiting_since = Some(agg_gui::clock::now());
                self.source = Some(job.host.clone());
                self.download = Some(job);
            }
            Err(e) => self.fail(e),
        }
    }
    pub(super) fn drain_download(&mut self) {
        use std::sync::mpsc::TryRecvError;
        while let Some(job) = &self.download {
            match job.samples.try_recv() {
                Ok(Ok(sample)) => {
                    self.waiting_since = None;
                    self.download_fraction = Some(if sample.complete {
                        1.
                    } else {
                        sample.bytes as f64 / sample.goal.max(1) as f64
                    });
                    self.work = sample.bytes as u64;
                    self.average = Some(sample.average_mbps);
                    self.second = sample.peak_mbps;
                    self.completed = if sample.complete {
                        BATCHES
                    } else {
                        (sample.bytes * BATCHES / sample.goal.max(1)).min(BATCHES - 1)
                    };
                    if sample.complete {
                        self.stop();
                    }
                }
                Ok(Err(e)) => self.fail(e),
                Err(TryRecvError::Disconnected) => self.fail("Download worker stopped".into()),
                Err(TryRecvError::Empty) => break,
            }
        }
    }
    pub(super) fn download_caption(&self, f: &Fonts) -> String {
        if self.work == 0 {
            f.tr("Direct file · up to 32 MiB or about 15 s · no file saved")
                .into()
        } else if f.language == crate::language::Language::Spanish {
            format!("{} de {} · el promedio incluye la conexión · máximo en 200 ms o la prueba completa",format_bytes(self.work),self.source.as_deref().unwrap_or_default())
        } else {
            format!("{} from {} · average includes connection time · peak uses 200 ms windows or the full run",format_bytes(self.work),self.source.as_deref().unwrap_or_default())
        }
    }
}

pub(super) fn address(session: &Rc<Session>, f: &Fonts, run: &Run) -> View {
    let view: View = if run.running {
        Box::new(
            label(f, run.source.as_deref().unwrap_or_default(), 14.)
                .with_name("bench-host")
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true),
        )
    } else {
        let edit = session.clone();
        Box::new(
            agg_gui::TextField::new(f.ui.clone())
                .with_text(session.url.borrow().clone())
                .with_placeholder("https://…")
                .with_select_all_on_focus(true)
                .with_name("bench-url")
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::CENTER)
                .with_font_size(14.)
                .with_padding(6.)
                .on_change(move |value| *edit.url.borrow_mut() = value.to_owned()),
        )
    };
    fixed(
        34.,
        Box::new(
            row()
                .with_v_anchor(VAnchor::STRETCH)
                .add(Box::new(label(
                    f,
                    f.tr(if run.running { "Source" } else { "File URL" }),
                    14.,
                )))
                .add_flex(view, 1.),
        ),
    )
}
