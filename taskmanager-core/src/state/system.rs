//! System Info keeps the selected category by name across inventory changes.
//! Desktop discovery runs on the same worker as live sampling.
use super::{monitor::Monitor, AppState};
use crate::MachineInfo;
use std::{
    cell::{Cell, RefCell},
    sync::{mpsc, Arc},
};

pub type ExportJob = mpsc::Receiver<Result<(), String>>;
pub type Export = fn(&'static str, String) -> Result<Option<ExportJob>, String>;

#[derive(Default)]
pub(crate) struct System {
    pub category: Cell<&'static str>,
    pub version: Cell<u64>,
    pub refreshing: Cell<bool>,
    pub export: Cell<Option<Export>>,
    pub pending: RefCell<Option<ExportJob>>,
    pub error: RefCell<Option<String>>,
    request: Cell<bool>,
}

impl AppState {
    pub(crate) fn system_info(&self) -> &System {
        &self.inner.system
    }
    pub fn reload_machine(&self) {
        let info = self.system_info();
        if self.replaying() || self.diagnostics().recording || info.refreshing.get() {
            return;
        }
        match self.inner.monitor.borrow_mut().as_mut() {
            Some(Monitor::Demo { sampler, .. }) => {
                sampler.refresh_machine_info();
            }
            Some(Monitor::Native(_)) => {
                info.request.set(true);
                info.refreshing.set(true);
            }
            None => return,
        }
        Self::changed(&info.version);
    }
    pub fn take_machine_request(&self) -> bool {
        self.system_info().request.take()
    }
    pub fn finish_machine_reload(&self, machine: Option<Arc<MachineInfo>>) {
        let info = self.system_info();
        if !info.refreshing.take() {
            return;
        }
        if let (Some(machine), Some(Monitor::Native(state))) =
            (machine, self.inner.monitor.borrow_mut().as_mut())
        {
            if !self.replaying() {
                self.set_processor_brand(machine.processor_brand());
            }
            state.set_machine(machine);
        }
        Self::changed(&info.version);
    }
    pub fn set_system_export(&self, export: Export) {
        self.system_info().export.set(Some(export));
    }
    pub(crate) fn export_system(&self, ext: &'static str, report: Result<String, String>) {
        let info = self.system_info();
        let Some(save) = info.export.get() else {
            return;
        };
        if info.pending.borrow().is_some() {
            return;
        }
        let result = report.and_then(|body| save(ext, body));
        *info.error.borrow_mut() = match result {
            Ok(job) => {
                *info.pending.borrow_mut() = job;
                None
            }
            Err(e) => Some(e),
        };
        Self::changed(&info.version);
    }
    pub fn poll_system_export(&self) {
        let info = self.system_info();
        let Some(job) = info.pending.take() else {
            return;
        };
        let result = match job.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                *info.pending.borrow_mut() = Some(job);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err("Export interrupted".into()),
        };
        *info.error.borrow_mut() = result.err();
        Self::changed(&info.version);
    }
}
