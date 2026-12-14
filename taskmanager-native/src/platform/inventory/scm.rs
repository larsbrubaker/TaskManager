//! Control only the exact local SCM service selected in the live report.
//! Never request elevation, force termination, or stop dependent services.
use std::{io, ptr::null};
use taskmanager_core::platform::inventory::{Row, ServiceAction, ServiceChange};
use windows_sys::Win32::System::Services::*;

struct Handle(SC_HANDLE);
impl Handle {
    fn new(raw: SC_HANDLE) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened successfully and is uniquely owned.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}
pub(super) struct Manager(Handle);
impl Manager {
    pub(super) fn open() -> io::Result<Self> {
        // SAFETY: null machine and database select the local active SCM.
        Handle::new(unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) }).map(Self)
    }
    fn verified(&self, row: &Row, access: u32) -> io::Result<Handle> {
        let name: Vec<_> = row[3].encode_utf16().chain([0]).collect();
        let Self(manager) = self;
        // SAFETY: the manager and terminated name are valid for this call.
        let handle = Handle::new(unsafe {
            OpenServiceW(manager.0, name.as_ptr(), SERVICE_QUERY_STATUS | access)
        })?;
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0;
        // SAFETY: writable buffer matches SC_STATUS_PROCESS_INFO. Handle has query access.
        if unsafe {
            QueryServiceStatusEx(
                handle.0,
                SC_STATUS_PROCESS_INFO,
                (&mut status as *mut SERVICE_STATUS_PROCESS).cast(),
                size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let matches = match row[1].as_str() {
            "Running" => {
                status.dwCurrentState == SERVICE_RUNNING
                    && status.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0
                    && status.dwProcessId != 0
                    && row[2].parse::<u32>() == Ok(status.dwProcessId)
            }
            "Stopped" => status.dwCurrentState == SERVICE_STOPPED && row[2] == "—",
            _ => false,
        };
        if !matches {
            return Err(io::Error::other("Service changed. Refresh and try again."));
        }
        Ok(handle)
    }
    pub(super) fn can_manage(&self, row: &Row) -> bool {
        let access = if row[1] == "Stopped" {
            SERVICE_START
        } else {
            SERVICE_START | SERVICE_STOP
        };
        self.verified(row, access).is_ok()
    }
}

pub(super) fn invoke(change: &ServiceChange) -> Result<(), String> {
    let access = match change.action {
        ServiceAction::Start => SERVICE_START,
        ServiceAction::Stop => SERVICE_STOP,
        ServiceAction::Restart => return Err("Restart requires a verified stop".into()),
    };
    let handle = Manager::open()
        .and_then(|m| m.verified(&change.row, access))
        .map_err(|e| e.to_string())?;
    // SAFETY: freshly verified service handle, no start arguments, valid output
    // storage for the stop control. Only the requested operation is sent.
    let ok = unsafe {
        if change.action == ServiceAction::Start {
            StartServiceW(handle.0, 0, null())
        } else {
            ControlService(
                handle.0,
                SERVICE_CONTROL_STOP,
                &mut SERVICE_STATUS::default(),
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    Ok(())
}
