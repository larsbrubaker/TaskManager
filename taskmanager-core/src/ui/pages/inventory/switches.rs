//! Reconcile switch positions when an inventory arrives. Keep indices only
//! within one report and follow each definition across reordered reports.
use super::*;
use crate::{settings::Motion, ui::instruments::transition::Transition};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Switches(RefCell<HashMap<usize, Transition>>);

type Key<'a> = (&'a str, &'a str);

fn index(req: Request, report: &Report) -> HashMap<Key<'_>, Option<usize>> {
    let mut rows = HashMap::new();
    for (i, row) in report.rows.iter().enumerate() {
        let key = (
            row[3].as_str(),
            if req == Request::Services {
                row[0].as_str()
            } else {
                ""
            },
        );
        rows.entry(key)
            .and_modify(|entry| *entry = None)
            .or_insert(Some(i));
    }
    rows
}

fn state(req: Request, report: &Report, i: usize) -> Option<bool> {
    let row = &report.rows[i];
    match req {
        Request::Startup if startup::has_state(report, i) => report
            .startup
            .get(&row[3])
            .filter(|item| item.editable)
            .map(|item| item.enabled),
        Request::Services
            if !crate::platform::inventory::ServiceAction::available(&row[1]).is_empty() =>
        {
            report
                .services
                .get(i)?
                .revision
                .map(|_| row[1] == "Running")
        }
        _ => None,
    }
}

impl Switches {
    pub fn refresh(&self, request: Request, old: &Listing, new: &Report, mode: Motion) {
        if !matches!(request, Request::Startup | Request::Services) {
            return;
        }
        let mut active = self.0.take();
        if mode == Motion::Off || old.stale || old.report.rows.is_empty() {
            return;
        }
        let previous = index(request, &old.report);
        let mut next = self.0.borrow_mut();
        for (key, slot) in index(request, new) {
            let (Some(&Some(i)), Some(j)) = (previous.get(&key), slot) else {
                continue;
            };
            let (Some(before), Some(after)) =
                (state(request, &old.report, i), state(request, new, j))
            else {
                continue;
            };
            let mut movement = active.remove(&i);
            if before != after {
                let from = movement
                    .as_ref()
                    .map_or(f64::from(before), Transition::last_value);
                movement = Some(Transition::navigation(from, f64::from(after), mode));
            }
            if let Some(slide) = movement.filter(Transition::is_animating) {
                next.insert(j, slide);
            }
        }
    }
    pub fn position(&self, i: usize, on: bool, frame: &motion::Frame) -> f64 {
        self.0
            .borrow_mut()
            .get_mut(&i)
            .map_or(f64::from(on), |t| frame.tick(t))
    }
}
