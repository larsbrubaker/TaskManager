//! The cells of the process list: what each says, painted and to a screen
//! reader. Both take the text of a process from [`Browser::process_text`]. A
//! screen reader reads a row in one go, so it is also told in words what the
//! picture shows: which column has no reading, whether a group or branch is
//! open and how deep a process is in the tree.
use super::*;
use crate::language::Language;
use std::hash::{DefaultHasher, Hash, Hasher};

const USER_TITLES: [&str; 6] = ["User", "PID", "Status", "Processes", "CPU", "Memory"];
const TITLES: [&str; 6] = ["Name", "PID", "Status", "User", "CPU", "Memory"];

impl Browser {
    pub(super) fn language(&self) -> Language {
        self.state.settings().language
    }

    pub(super) fn title(&self, field: usize) -> &'static str {
        let title = if field == 4 && self.state.settings().per_core {
            "CPU / core"
        } else if self.sessions.is_some() {
            USER_TITLES[field]
        } else {
            TITLES[field]
        };
        self.language().text(title)
    }

    /// Names supplied by the OS are kept verbatim, even that of an account
    /// which coincides with a translatable status or placeholder.
    fn process_text(&self, p: &ProcessRow, field: usize) -> String {
        let tr = |text: String| self.language().text(&text).to_owned();
        match field {
            0 => p.name.clone(),
            1 => p.key.pid.to_string(),
            2 => tr(format!("{:?}", p.status)),
            3 if self.sessions.is_some() => String::new(),
            3 => match &p.user {
                Reading::Value(user) => user.clone(),
                missing => tr(display(missing.as_ref(), Clone::clone)),
            },
            4 => tr(percent(p.cpu_pct.map(|v| v * self.state.process_scale()))),
            _ => tr(display(p.memory, format_bytes)),
        }
    }

    /// Types of process are ours to translate, the names of users are not.
    fn group_name<'a>(&self, name: &'a str) -> &'a str {
        if self.query.borrow().mode == 1 {
            self.language().text(name)
        } else {
            name
        }
    }

    /// What the cell says to a screen reader.
    pub(super) fn spoken(&self, row: usize, field: usize) -> String {
        let rows = self.rows.borrow();
        match rows.get(row) {
            Some(Entry::Group(name, totals)) => self.spoken_group(name, totals, field),
            Some(entry) => self.spoken_process(entry, field),
            None => String::new(),
        }
    }

    fn spoken_process(&self, entry: &Entry, field: usize) -> String {
        let latest = self.latest.borrow();
        let table = latest.as_ref().and_then(|s| s.processes.value());
        let Some(p) = entry.key().and_then(|key| table?.get(&key)) else {
            return String::new();
        };
        let text = self.process_text(p, field);
        match field {
            0 => {
                let Entry::Tree { key, depth, branch } = entry else {
                    return text;
                };
                let text = format!("{text}, {} {}", self.language().text("Level"), depth + 1);
                if *branch {
                    let open = !self.query.borrow().folded.contains(key);
                    self.with_disclosure(&text, open)
                } else {
                    text
                }
            }
            1 => format!("PID {text}"),
            2 if p.status == crate::process::ProcessStatus::Unknown => self.lacking(field, &text),
            3 if self.sessions.is_none() => self.or_lacking(field, &p.user, text),
            4 => self.or_lacking(field, &p.cpu_pct, text),
            5 => self.or_lacking(field, &p.memory, text),
            _ => text,
        }
    }

    fn spoken_group(&self, name: &str, totals: &order::Totals, field: usize) -> String {
        let lang = self.language();
        let users = self.sessions.is_some();
        let count = || match totals.count {
            1 => lang.text("1 process").to_owned(),
            n => format!("{n} {}", lang.text("processes")),
        };
        match field {
            0 => {
                // An owner the system can't tell is listed as `display` has it.
                let owner = if users { 0 } else { 3 };
                let label = match name {
                    "—" => self.lacking(owner, "Unsupported"),
                    "Unavailable" => self.lacking(owner, name),
                    _ => self.group_name(name).to_owned(),
                };
                let open = !self.query.borrow().is_collapsed(name);
                if users {
                    self.with_disclosure(&label, open)
                } else {
                    self.with_disclosure(&format!("{label}, {}", count()), open)
                }
            }
            2 if users => match self.query.borrow().logins.get(name) {
                Some(status) => lang.text(status).to_owned(),
                // Not logged in, or the logins could not be read.
                None => lang.text("No known login").to_owned(),
            },
            3 if users => count(),
            4 | 5 => {
                let text = totals.value(field);
                let (known, partial) = if field == 4 {
                    (totals.cpu.is_some(), totals.missing_cpu)
                } else {
                    (totals.memory.is_some(), totals.missing_memory)
                };
                if !known {
                    self.lacking(field, &text)
                } else if partial {
                    format!("{} {}", lang.text("At least"), text.trim_end_matches('+'))
                } else {
                    text
                }
            }
            _ => String::new(),
        }
    }

    /// `text`, or when there is no such reading, which one that is.
    fn or_lacking<T>(&self, field: usize, reading: &Reading<T>, text: String) -> String {
        match reading {
            Reading::Value(_) => text,
            Reading::Unavailable => self.lacking(field, "Unavailable"),
            Reading::Unsupported => self.lacking(field, "Unsupported"),
        }
    }

    fn lacking(&self, field: usize, why: &str) -> String {
        format!("{}: {}", self.title(field), self.language().text(why))
    }

    fn with_disclosure(&self, text: &str, open: bool) -> String {
        let state = if open { "Expanded" } else { "Collapsed" };
        format!("{text}, {}", self.language().text(state))
    }

    /// A number that stays with the process or group on `row` when the list is
    /// sorted or sampled again. A reused pid is another process.
    pub(super) fn identity(&self, row: usize) -> u64 {
        let rows = self.rows.borrow();
        let mut hasher = DefaultHasher::new();
        match rows.get(row) {
            Some(Entry::Group(name, _)) => ("group", name).hash(&mut hasher),
            Some(entry) => ("process", entry.key()).hash(&mut hasher),
            None => {}
        }
        hasher.finish()
    }
}

pub(super) fn paint(
    b: &Browser,
    field: usize,
    cell: &CellInfo<'_>,
    ctx: &mut dyn DrawCtx,
    alpha: f64,
) {
    let rows = b.rows.borrow();
    let Some(entry) = rows.get(cell.row) else {
        return;
    };
    let r = cell.rect;
    let v = cell.visuals;
    ctx.set_font(cell.font.clone());
    let fill = |ctx: &mut dyn DrawCtx, color: Color, fraction: f64| {
        ctx.set_fill_color(color);
        ctx.begin_path();
        ctx.rect(
            r.x,
            r.y + 1.,
            r.width * fraction.clamp(0., 1.),
            r.height - 2.,
        );
        ctx.fill();
    };
    if let Entry::Group(name, totals) = entry {
        // Extend through internal cell clips so the group tint follows
        // the row corners without rounding each column separately.
        let left = if cell.col == 0 { 0. } else { 8. };
        let right = if cell.col == 5 { 0. } else { 8. };
        ctx.set_fill_color(v.accent.with_alpha(0.12));
        ctx.begin_path();
        ctx.rounded_rect(r.x - left, r.y, r.width + left + right, r.height, 8.);
        ctx.fill();
        let users = b.sessions.is_some();
        if users {
            match field {
                2 => {
                    let q = b.query.borrow();
                    let status = q.logins.get(name);
                    draw_text(
                        ctx,
                        r,
                        status.map_or("—", |s| b.language().text(s)),
                        false,
                        inventory::Sessions::status_color(status.map(String::as_str)),
                    );
                }
                3 => draw_text(ctx, r, &totals.count.to_string(), false, v.text_color),
                _ => {}
            }
        }
        if field == 0 {
            let q = b.query.borrow();
            b.disclosure(ctx, r, v.accent, entry, !q.is_collapsed(name));
            let label = b.group_name(name);
            let mut rect = r;
            rect.x += 17.;
            rect.width -= 17.;
            let text = if users {
                label.to_owned()
            } else {
                format!("{label} ({})", totals.count)
            };
            draw_text(ctx, rect, &text, false, v.text_color);
        }
        if field >= 4 {
            let fraction = b.usage.borrow_mut().fraction(name, field - 4);
            if let Some(f) = fraction {
                let ch = if field == 5 && f >= 0.5 {
                    Channel::Thermals
                } else {
                    Channel::Cpu
                };
                fill(ctx, ink(ch).with_alpha(0.32), f);
            }

            draw_text(
                ctx,
                r,
                b.language().text(&totals.value(field)),
                true,
                v.text_color,
            );
        }
        return;
    }
    let latest = b.latest.borrow();
    let Some(s) = latest.as_ref() else { return };
    let Some(p) = entry.key().and_then(|key| s.processes.value()?.get(&key)) else {
        return;
    };
    let color = if p.is_exited() {
        fill(ctx, ink(Channel::Kernel).with_alpha(0.12), 1.);
        ink(Channel::Kernel)
    } else {
        if matches!(field, 4 | 5) {
            let fraction = b.state.telemetry().and_then(|data| {
                usage::process_fraction(p, s, field, &data, b.state.settings().motion)
            });
            if let Some(f) = fraction {
                fill(ctx, ink(Channel::Cpu).with_alpha(0.22), f);
            }
        }
        v.text_color
    };
    let text = b.process_text(p, field);
    let mut rect = r;
    if field == 0 {
        if b.sessions.is_some() {
            rect.x += 20.;
            rect.width -= 20.;
        }
        if let Entry::Tree { depth, branch, key } = entry {
            let offset = (*depth as f64 * 14.).min(r.width * 0.6);
            rect.x += offset;
            rect.width -= offset;
            if *branch {
                b.disclosure(
                    ctx,
                    rect,
                    v.accent,
                    entry,
                    !b.query.borrow().folded.contains(key),
                );
            }
            rect.x += 17.;
            rect.width -= 17.;
        }
        b.icons.borrow_mut().paint(
            ctx,
            Rect::new(rect.x + 6., rect.y + (rect.height - 22.) / 2., 22., 22.),
            p,
            b.state.replaying(),
            b.state.settings().motion,
            alpha,
        );
        rect.x += 23.;
        rect.width -= 23.;
    }
    draw_text(ctx, rect, &text, field >= 4, color);
}
