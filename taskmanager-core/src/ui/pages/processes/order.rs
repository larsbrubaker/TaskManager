//! Transform one snapshot into stable process identities and optional group
//! headers. Unknown readings sort after measured values in either direction.

use super::*;
use std::{cmp::Ordering, collections::BTreeMap};

/// A partial sum is a lower bound, including when the measured portion is zero.
#[derive(Default)]
pub(super) struct Totals {
    pub count: usize,
    pub cpu: Option<f64>,
    pub memory: Option<u64>,
    pub missing_cpu: bool,
    pub missing_memory: bool,
}
impl Totals {
    fn add(&mut self, p: &ProcessRow) {
        self.count += 1;
        if let Some(value) = p.cpu_pct.value() {
            *self.cpu.get_or_insert(0.) += f64::from(*value);
        } else {
            self.missing_cpu = true;
        }
        if let Some(value) = p.memory.value() {
            let sum = self.memory.get_or_insert(0);
            *sum = sum.saturating_add(*value);
        } else {
            self.missing_memory = true;
        }
    }
    pub fn value(&self, col: usize) -> String {
        let (text, partial) = match col {
            4 => (
                self.cpu.map(crate::format::format_percent),
                self.missing_cpu,
            ),
            5 => (self.memory.map(format_bytes), self.missing_memory),
            _ => return String::new(),
        };
        match text {
            None => "Unavailable".into(),
            Some(value) if partial => format!("{value}+"),
            Some(value) => value,
        }
    }
}

pub(super) enum Entry {
    Group(String, Totals),
    Process(ProcessKey),
    Tree {
        key: ProcessKey,
        depth: usize,
        branch: bool,
    },
}

impl Entry {
    pub fn key(&self) -> Option<ProcessKey> {
        match self {
            Self::Process(k) | Self::Tree { key: k, .. } => Some(*k),
            _ => None,
        }
    }
    pub fn is_group(&self, name: &str) -> bool {
        matches!(self, Self::Group(group, _) if group == name)
    }
}

pub(super) struct Query {
    pub search: String,
    pub mode: usize,
    pub sort: usize,
    pub desc: bool,
    pub users: bool,
    pub logins: BTreeMap<String, String>,
    pub hidden: Option<crate::Pid>,
    pub scale: f32,
    pub folded: HashSet<ProcessKey>,
    pub collapsed: HashSet<String>,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            search: String::new(),
            mode: 0,
            sort: 4,
            desc: true,
            collapsed: HashSet::new(),
            folded: HashSet::new(),
            users: false,
            logins: BTreeMap::new(),
            hidden: None,
            scale: 1.,
        }
    }
}

impl Query {
    pub fn is_collapsed(&self, name: &str) -> bool {
        self.users != self.collapsed.contains(name)
    }
    pub fn sort_by(&mut self, col: usize) {
        self.desc = if self.sort == col {
            !self.desc
        } else {
            col >= 4
        };
        self.sort = col;
    }
    fn matches(&self, p: &ProcessRow) -> bool {
        self.search.is_empty()
            || p.name.to_lowercase().contains(&self.search)
            || p.key.pid.to_string().contains(&self.search)
            || p.user
                .value()
                .is_some_and(|u| u.to_lowercase().contains(&self.search))
    }
    fn compare(&self, a: &ProcessRow, b: &ProcessRow) -> Ordering {
        let reverse = |ord: Ordering| if self.desc { ord.reverse() } else { ord };
        let order = match self.sort {
            0 => reverse(a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            1 => reverse(a.key.pid.cmp(&b.key.pid)),
            2 => reverse(format!("{:?}", a.status).cmp(&format!("{:?}", b.status))),
            3 => known(&a.user, &b.user, self.desc, Ord::cmp),
            4 => known(&a.cpu_pct, &b.cpu_pct, self.desc, f32::total_cmp),
            _ => known(&a.memory, &b.memory, self.desc, Ord::cmp),
        };
        order.then_with(|| a.key.cmp(&b.key))
    }
    // Walk iteratively to support deep trees. Filtered results are flat so a
    // matching child stays discoverable even under a collapsed parent.
    fn tree(&self, table: &crate::ProcessTable) -> Vec<Entry> {
        let mut roots: Vec<_> = table
            .iter()
            .filter(|p| table.parent_of(&p.key).is_none())
            .collect();
        roots.sort_unstable_by(|a, b| self.compare(a, b));
        let mut stack: Vec<_> = roots.into_iter().rev().map(|r| (r, 0)).collect();
        let mut entries = Vec::new();
        while let Some((p, depth)) = stack.pop() {
            let mut children = table.children_of(&p.key);
            if Some(p.key.pid) == self.hidden {
                children.sort_unstable_by(|a, b| self.compare(a, b));
                stack.extend(children.into_iter().rev().map(|r| (r, depth)));
                continue;
            }
            entries.push(Entry::Tree {
                key: p.key,
                depth,
                branch: !children.is_empty(),
            });
            if !self.folded.contains(&p.key) {
                children.sort_unstable_by(|a, b| self.compare(a, b));
                stack.extend(children.into_iter().rev().map(|r| (r, depth + 1)));
            }
        }
        entries
    }

    pub fn entries(&self, table: &crate::ProcessTable) -> Vec<Entry> {
        if self.mode == 3 && self.search.is_empty() {
            return self.tree(table);
        }
        let mut rows: Vec<_> = table
            .iter()
            .filter(|p| {
                Some(p.key.pid) != self.hidden && (!self.users || !p.is_exited()) && self.matches(p)
            })
            .collect();
        rows.sort_unstable_by(|a, b| self.compare(a, b));
        if self.mode == 0 || self.mode == 3 {
            return rows.into_iter().map(|p| Entry::Process(p.key)).collect();
        }
        let mut groups = BTreeMap::<String, (Totals, Vec<ProcessKey>)>::new();
        for p in rows {
            let name = if self.mode == 1 {
                match p.kind {
                    crate::process::ProcessKind::Application => "Applications".into(),
                    crate::process::ProcessKind::Background => "Background processes".into(),
                }
            } else {
                display(p.user.as_ref(), Clone::clone)
            };
            let (totals, keys) = groups.entry(name).or_default();
            totals.add(p);
            keys.push(p.key);
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        for (_, (totals, _)) in &mut groups {
            totals.cpu = totals.cpu.map(|cpu| cpu * f64::from(self.scale));
        }
        if self.users {
            // Complete measurements first, lower bounds next and unknowns last.
            groups.sort_by(|(a, (x, xs)), (b, (y, ys))| {
                let order = match self.sort {
                    4 => x.missing_cpu.cmp(&y.missing_cpu).then_with(|| {
                        known(&x.cpu.into(), &y.cpu.into(), self.desc, f64::total_cmp)
                    }),
                    5 => x.missing_memory.cmp(&y.missing_memory).then_with(|| {
                        known(&x.memory.into(), &y.memory.into(), self.desc, Ord::cmp)
                    }),
                    3 if self.desc => y.count.cmp(&x.count),
                    3 => x.count.cmp(&y.count),
                    2 => match (self.logins.get(a), self.logins.get(b)) {
                        (Some(x), Some(y)) if self.desc => y.cmp(x),
                        (Some(x), Some(y)) => x.cmp(y),
                        (Some(_), None) => Ordering::Less,
                        (None, Some(_)) => Ordering::Greater,
                        _ => Ordering::Equal,
                    },
                    // An owner has no PID: it goes by its first process, which
                    // the sort above has put first.
                    1 if self.desc => ys.first().cmp(&xs.first()),
                    1 => xs.first().cmp(&ys.first()),
                    0 if self.desc => b.cmp(a),
                    _ => a.cmp(b),
                };
                order.then_with(|| a.cmp(b))
            });
        }
        let mut out = Vec::new();
        for (name, (totals, keys)) in groups {
            out.push(Entry::Group(name.clone(), totals));
            if !self.is_collapsed(&name) {
                out.extend(keys.into_iter().map(Entry::Process));
            }
        }
        out
    }
}

fn known<T>(
    a: &Reading<T>,
    b: &Reading<T>,
    desc: bool,
    cmp: impl Fn(&T, &T) -> Ordering,
) -> Ordering {
    match (a.value(), b.value()) {
        (Some(a), Some(b)) => {
            if desc {
                cmp(b, a)
            } else {
                cmp(a, b)
            }
        }
        (None, None) => Ordering::Equal,
        (Some(_), _) => Ordering::Less,
        _ => Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pid, ProcessTable};
    fn fixture() -> ProcessTable {
        let mut parent = ProcessRow::new(ProcessKey::new(12, 1), "Editor");
        parent.cpu_pct = Reading::Value(0.);
        parent.user = Reading::Value("Olivia".into());
        let mut child = ProcessRow::new(ProcessKey::new(20, 2), "Renderer");
        child.parent = Some(Pid(12));
        child.cpu_pct = Reading::Value(35.);
        let other = ProcessRow::new(ProcessKey::new(52, 3), "Worker");
        ProcessTable::new(vec![parent, child, other])
    }
    fn pids(q: &Query) -> Vec<u32> {
        q.entries(&fixture())
            .iter()
            .filter_map(|e| e.key().map(|k| k.pid.0))
            .collect()
    }
    #[test]
    fn hiding_the_monitor_keeps_its_children_and_scales_owner_totals() {
        let mut q = Query {
            mode: 3,
            hidden: Some(Pid(12)),
            scale: 8.,
            ..Default::default()
        };
        assert_eq!(pids(&q), [20, 52]);
        q.mode = 2;
        let entries = q.entries(&fixture());
        let Entry::Group(_, totals) = &entries[0] else {
            panic!("missing group")
        };
        assert_eq!(totals.value(4), "280.0%+");
    }
    #[test]
    fn sorting_keeps_unknowns_last_and_search_checks_all_three_fields() {
        let mut q = Query::default();
        assert_eq!(pids(&q), [20, 12, 52]);
        q.sort_by(4);
        assert_eq!(pids(&q), [12, 20, 52]);
        for (query, id) in [("oliv", 12), ("render", 20), ("52", 52)] {
            q.search = query.into();
            assert_eq!(pids(&q), [id]);
        }
    }
    #[test]
    fn tree_search_reaches_folded_children_and_recycled_pids_do_not_inherit_folds() {
        let mut q = Query {
            mode: 3,
            ..Query::default()
        };
        assert_eq!(pids(&q), [12, 20, 52]);
        q.folded.insert(ProcessKey::new(12, 0));
        assert_eq!(pids(&q), [12, 20, 52]);
        q.folded.insert(ProcessKey::new(12, 1));
        assert_eq!(pids(&q), [12, 52]);
        q.search = "renderer".into();
        assert_eq!(pids(&q), [20]);
    }
    #[test]
    fn partial_totals_preserve_zero_and_ignore_exited_users() {
        let mut q = Query {
            mode: 2,
            users: true,
            ..Query::default()
        };
        let entries = q.entries(&fixture());
        assert_eq!(entries.len(), 2);
        let Entry::Group(_, owner) = &entries[0] else {
            panic!("missing owner")
        };
        assert_eq!(owner.value(4), "0.0%");
        assert_eq!(owner.value(5), "Unavailable");
        let Entry::Group(_, unknown) = &entries[1] else {
            panic!("missing second group")
        };
        assert_eq!(unknown.value(4), "35.0%+");
        q.collapsed.insert("Olivia".into());
        assert_eq!(pids(&q), [12]);
    }
    #[test]
    fn owner_group_can_be_collapsed() {
        let mut q = Query {
            mode: 2,
            ..Query::default()
        };
        q.collapsed.insert("Olivia".into());
        assert_eq!(pids(&q), [20, 52]);
    }
}

#[cfg(test)]
mod group_sort_tests {
    use super::*;
    #[test]
    fn owners_rank_by_measured_cpu_then_alphabetically() {
        let mut table = crate::ProcessTable::default();
        for (i, (name, cpu)) in [
            ("absent", None),
            ("idle", Some(0.)),
            ("busy", Some(35.)),
            ("worker", Some(12.)),
        ]
        .into_iter()
        .enumerate()
        {
            let mut row = ProcessRow::new(ProcessKey::new(i as u32, 1), name);
            row.user = Reading::Value(name.into());
            row.cpu_pct = cpu.into();
            table.push(row);
        }
        let q = Query {
            mode: 2,
            users: true,
            ..Query::default()
        };
        let owners: Vec<_> = q
            .entries(&table)
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Group(name, _) => Some(name),
                _ => None,
            })
            .collect();
        assert_eq!(owners, ["busy", "worker", "idle", "absent"]);
    }

    /// Each goes where the first of its processes, in that order, would.
    #[test]
    fn owners_follow_a_sort_by_pid_both_ways() {
        let mut table = crate::ProcessTable::default();
        for (pid, owner) in [
            (30, "zoe"),
            (5, "zoe"),
            (20, "ann"),
            (10, "ann"),
            (40, "max"),
        ] {
            let mut row = ProcessRow::new(ProcessKey::new(pid, 1), "worker");
            row.user = Reading::Value(owner.into());
            table.push(row);
        }
        let mut q = Query {
            mode: 2,
            users: true,
            ..Query::default()
        };
        let shown = |q: &Query| -> Vec<String> {
            let entries = q.entries(&table).into_iter();
            entries
                .map(|entry| match entry {
                    Entry::Group(name, _) => name,
                    entry => entry
                        .key()
                        .map_or_else(String::new, |k| k.pid.0.to_string()),
                })
                .collect()
        };
        q.sort_by(1);
        assert_eq!(shown(&q), ["zoe", "ann", "max"]);
        q.sort_by(1);
        assert_eq!(shown(&q), ["max", "zoe", "ann"]);
        q.collapsed.insert("zoe".into());
        assert_eq!(shown(&q), ["max", "zoe", "30", "5", "ann"]);
    }
}
