//! The account running a task and the sign-ins that trigger it are independent.
//! A broader trigger scope can be inspected, but never changed from this list.
use super::{source, Language, Report, StartupSource};

#[derive(Clone, Copy)]
pub(super) struct Scope {
    any: bool,
    count: Option<u32>,
}

pub(super) fn restriction(report: &Report, i: usize) -> Option<Scope> {
    if source(report, i) != Some(StartupSource::LogonTask) {
        return None;
    }
    let any = report.startup_any_sign_in.contains(&i);
    let count = report.startup_triggers.get(&i).copied().filter(|&n| n > 1);
    (any || count.is_some()).then_some(Scope { any, count })
}

impl Scope {
    pub(super) fn note(self) -> &'static str {
        if self.any {
            "Any user signing in can trigger this task. Review it in Task Scheduler."
        } else {
            "Other triggers also use this task. Review it in Task Scheduler."
        }
    }

    pub(super) fn badge(self, lang: Language) -> String {
        let mut parts = vec![lang.text("Read only").to_owned()];
        if self.any {
            parts.push(lang.text("Any sign-in").to_owned());
        }
        if let Some(count) = self.count {
            parts.push(format!("{count} {}", lang.text("triggers")));
        }
        parts.join("  ·  ")
    }
}
