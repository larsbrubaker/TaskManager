//! Desktop release checks outlive the current page. The native shell owns the
//! transport and browser. The core accepts only a stable TaskManager tag.
use super::AppState;
use semver::Version;
use std::{
    cell::{Cell, RefCell},
    sync::mpsc::{Receiver, TryRecvError},
};
use web_time::Instant;

pub const RELEASES: &str = "https://github.com/larsbrubaker/TaskManager/releases";
pub type CheckJob = Receiver<Result<Vec<u8>, String>>;
type Check = Box<dyn Fn() -> Result<CheckJob, String>>;
type Browse = Box<dyn Fn(&str) -> Result<(), String>>;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking(Instant),
    Current,
    Available(String),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Updates {
    check: RefCell<Option<Check>>,
    browse: RefCell<Option<Browse>>,
    pending: RefCell<Option<CheckJob>>,
    status: RefCell<Status>,
    version: Cell<u64>,
    status_version: Cell<u64>,
    result_at: Cell<Option<Instant>>,
    dismissed: Cell<bool>,
}

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}
fn compare(json: &[u8], installed: &str) -> Result<Status, String> {
    let release: Release =
        serde_json::from_slice(json).map_err(|_| "Unexpected release data from GitHub")?;
    let tag = release.tag_name;
    let version = tag
        .strip_prefix('v')
        .and_then(|s| Version::parse(s).ok())
        .ok_or("GitHub returned an invalid version tag")?;
    if release.draft || release.prerelease || !version.pre.is_empty() {
        return Err("No stable release was returned".into());
    }
    let current = Version::parse(installed).map_err(|_| "Unknown installed version")?;
    Ok(if version.cmp_precedence(&current).is_gt() {
        Status::Available(tag)
    } else {
        Status::Current
    })
}

impl AppState {
    /// Install once after loading preferences. The browser demo has no installed binary.
    pub fn enable_updates(
        &self,
        check: impl Fn() -> Result<CheckJob, String> + 'static,
        browse: impl Fn(&str) -> Result<(), String> + 'static,
    ) {
        let u = &self.inner.updates;
        *u.check.borrow_mut() = Some(Box::new(check));
        *u.browse.borrow_mut() = Some(Box::new(browse));
        if self.settings().check_at_launch {
            self.check_updates();
        }
    }
    pub fn updates_enabled(&self) -> bool {
        self.inner.updates.check.borrow().is_some()
    }
    pub fn update_status(&self) -> Status {
        self.inner.updates.status.borrow().clone()
    }
    pub(crate) fn update_version(&self) -> u64 {
        self.inner.updates.version.get()
    }
    // Dismissing a header announcement leaves the Settings actions intact.
    pub(crate) fn update_line_key(&self) -> (u64, Option<crate::settings::Motion>) {
        let u = &self.inner.updates;
        (
            u.status_version.get(),
            u.pending.borrow().is_some().then(|| self.settings().motion),
        )
    }
    pub(crate) fn update_result_at(&self) -> Option<Instant> {
        self.inner.updates.result_at.get()
    }
    fn publish_update(&self, status: Status) {
        let u = &self.inner.updates;
        let reveal = matches!(
            status,
            Status::Current | Status::Available(_) | Status::Failed(_)
        ) && self.settings().motion != crate::settings::Motion::Off;
        u.result_at.set(reveal.then(agg_gui::clock::now));
        *u.status.borrow_mut() = status;
        u.dismissed.set(false);
        Self::changed(&u.version);
        u.status_version.set(u.version.get());
    }
    pub fn check_updates(&self) {
        let u = &self.inner.updates;
        if u.pending.borrow().is_some() {
            return;
        }
        let start = u.check.borrow();
        let Some(check) = start.as_ref() else { return };
        match check() {
            Ok(job) => {
                *u.pending.borrow_mut() = Some(job);
                self.publish_update(Status::Checking(agg_gui::clock::now()));
            }
            Err(e) => self.publish_update(Status::Failed(e)),
        }
    }
    pub fn poll_updates(&self) {
        let mut pending = self.inner.updates.pending.borrow_mut();
        let Some(job) = pending.as_ref() else { return };
        let result = match job.try_recv() {
            Ok(result) => result.and_then(|bytes| compare(&bytes, env!("CARGO_PKG_VERSION"))),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The release check stopped unexpectedly".into()),
        };
        *pending = None;
        drop(pending);
        self.publish_update(result.unwrap_or_else(Status::Failed));
    }
    pub(crate) fn announced_update(&self) -> Option<String> {
        if self.inner.updates.dismissed.get() {
            return None;
        }
        if let Status::Available(tag) = self.update_status() {
            Some(tag)
        } else {
            None
        }
    }
    pub(crate) fn dismiss_update(&self) {
        self.inner.updates.dismissed.set(true);
        Self::changed(&self.inner.updates.version);
    }
    pub(crate) fn open_releases(&self) {
        // Never follow URLs supplied by the response.
        let url = match self.update_status() {
            Status::Available(tag) => format!("{RELEASES}/tag/{tag}"),
            _ => RELEASES.to_owned(),
        };
        let open = self.inner.updates.browse.borrow();
        if let Some(open) = open.as_ref() {
            match open(&url) {
                Ok(()) => self.dismiss_update(),
                Err(e) => {
                    self.publish_update(Status::Failed(format!("Could not open releases · {e}")));
                    self.show_settings();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn response(tag: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({"tag_name":tag,"prerelease":false,"draft":false}))
            .unwrap()
    }
    #[test]
    fn compares_numeric_versions_without_build_metadata() {
        assert_eq!(
            compare(&response("v1.10.0"), "1.9.0").unwrap(),
            Status::Available("v1.10.0".into())
        );
        for tag in ["v1.8.0", "v1.9.0", "v1.9.0+build"] {
            assert_eq!(compare(&response(tag), "1.9.0").unwrap(), Status::Current);
        }
        assert!(matches!(
            compare(&response("v1.9.0"), "1.9.0-beta.2"),
            Ok(Status::Available(_))
        ));
    }
    #[test]
    fn rejects_unpublished_and_untrusted_release_data() {
        for tag in [
            "v9.0.0-rc.1",
            "latest",
            "9.0.0",
            "v9.0.0/../bad",
            "v9.0.0?url=x",
        ] {
            assert!(compare(&response(tag), "1.0.0").is_err());
        }
        for field in ["draft", "prerelease"] {
            let mut json: serde_json::Value = serde_json::from_slice(&response("v2.0.0")).unwrap();
            json[field] = true.into();
            assert!(compare(&serde_json::to_vec(&json).unwrap(), "1.0.0").is_err());
        }
        assert!(compare(b"{}", "1.0.0").is_err());
    }
}
