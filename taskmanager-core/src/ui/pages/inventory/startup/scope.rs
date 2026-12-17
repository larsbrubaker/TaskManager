//! The account running a task and the sign-ins that trigger it are independent.
//! A broader trigger scope can be inspected, but never changed from this list.
use super::{source, Fonts, Language, Report, StartupSource, View};
use agg_gui::Widget;

#[derive(Clone, Copy)]
pub(super) struct Scope {
    any: bool,
    multiple: bool,
    count: Option<u32>,
}

pub(super) fn restriction(report: &Report, i: usize) -> Option<Scope> {
    if source(report, i) != Some(StartupSource::LogonTask) {
        return None;
    }
    let any = report.startup_any_sign_in.contains(&i);
    let count = report.startup_triggers.get(&i).copied().filter(|&n| n > 1);
    let multiple = !extra(report, i).is_empty();
    (any || multiple || count.is_some()).then_some(Scope {
        any,
        count,
        multiple,
    })
}

impl Scope {
    pub(super) fn note(self) -> &'static str {
        if self.any {
            "Any user signing in can trigger this task. Review it in Task Scheduler."
        } else if self.multiple {
            "This task starts several programs. Review it in Task Scheduler."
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

pub(super) fn extra(report: &Report, i: usize) -> &[String] {
    if source(report, i) != Some(StartupSource::LogonTask) {
        return &[];
    }
    report
        .startup_extra_programs
        .get(&i)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

pub(super) fn programs(list: &super::Listing, i: usize, f: &Fonts) -> Option<View> {
    let report = &list.report;
    let rest = extra(report, i);
    if rest.is_empty() {
        return None;
    }
    let paths = std::iter::once(&report.rows[i][2])
        .chain(rest)
        .collect::<Vec<_>>();
    let selected = paths
        .iter()
        .position(|path| path.to_lowercase().contains(&list.query))
        .unwrap_or_default();
    let labels = paths
        .iter()
        .enumerate()
        .map(|(n, path)| {
            let name = path.rsplit('\\').next().unwrap_or(path);
            format!("{}/{}  ·  {name}", n + 1, paths.len())
        })
        .collect();
    Some(Box::new(
        agg_gui::ComboBox::new(labels, selected, f.ui.clone())
            .with_item_tooltips(paths.into_iter().cloned().collect())
            .with_name("startup-programs")
            .with_h_anchor(agg_gui::HAnchor::STRETCH)
            .with_v_anchor(agg_gui::VAnchor::CENTER)
            .with_font_size(13.),
    ))
}
