//! Virtualized process browser. The table and search field stay mounted while
//! readings change. Row positions belong only to the displayed snapshot.

mod actions;
mod details;
mod faults;
pub(super) mod icons;
mod keyboard;
mod order;
mod properties;
mod rankings;
mod usage;
use super::*;
use crate::{format::format_bytes, process::ProcessRow, ProcessKey, Snapshot};
use agg_gui::{
    Button, CellInfo, ComboBox, DrawCtx, EventResult, Rebuilder, Rect, SizedBox, TableColumn,
    TableRows,
};
use order::{Entry, Query};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    sync::Arc,
};

use crate::ui::instruments::transition::Transition;

#[derive(PartialEq)]
enum Branch {
    Group(String),
    Tree(ProcessKey),
}

struct Turn {
    branch: Branch,
    arrow: Transition,
    progress: f64,
    children: std::ops::Range<usize>,
}

impl Branch {
    fn matches(&self, row: &Entry) -> bool {
        match (self, row) {
            (Self::Group(a), _) => row.is_group(a),
            (Self::Tree(a), Entry::Tree { key, .. }) => a == key,
            _ => false,
        }
    }

    // Resolve again on every live resort so only the expanded descendants move.
    fn children(&self, rows: &[Entry]) -> std::ops::Range<usize> {
        let Some(index) = rows.iter().position(|e| self.matches(e)) else {
            return 0..0;
        };
        let start = index + 1;
        let count = rows[start..]
            .iter()
            .take_while(|row| match (&rows[index], row) {
                (Entry::Group(..), Entry::Process(_)) => true,
                (Entry::Tree { depth: a, .. }, Entry::Tree { depth: b, .. }) => b > a,
                _ => false,
            })
            .count();
        start..start + count
    }
}

/// Retain the current frame and deadlines when Settings rebuilds the page.
/// No callbacks, sampled rows, process identities or actions live here.
#[derive(Default)]
pub(crate) struct Presentation {
    properties: properties::Panel,
    context: ranking::Switch,
    ranking: ranking::Switch,
    subset: ranking::Switch,
    calls: ranking::Switch,
    io_details: ranking::Switch,
    memory: ranking::Switch,
    page_ins: ranking::Switch,
}

struct Browser {
    icons: icons::Shared,
    turn: RefCell<Option<Turn>>,
    state: AppState,
    query: RefCell<Query>,
    sessions: Option<Rc<inventory::Sessions>>,
    usage: RefCell<usage::Usage>,
    motion: Rc<Presentation>,
    version: Cell<u64>,
    sources: Cell<(u64, u64)>,
    latest: RefCell<Option<Arc<Snapshot>>>,
    rows: RefCell<Vec<Entry>>,
    revision: Cell<Option<u64>>,
    scroll: Rc<Cell<Option<usize>>>,
    selected: Cell<Option<ProcessKey>>,
    /// The group header that is the current row, if it is not a process.
    /// Then no process is selected.
    group: Rc<RefCell<Option<String>>>,
    /// Asks the table to scroll to the current row in its next layout.
    reveal_row: Rc<Cell<bool>>,
    reveal: RefCell<Option<std::sync::mpsc::Receiver<Result<(), crate::ActionError>>>>,
    confirm: Cell<Option<(ProcessKey, bool)>>,
    message: RefCell<String>,
}

impl Browser {
    fn version(&self) -> u64 {
        let selected = self.state.selected_process();
        if self.selected.replace(selected) != selected {
            self.group.take();
            self.reset_actions();
            self.version.set(self.version.get().wrapping_add(1));
        }
        self.poll_reveal();
        // Rewinding can decrease the generation just as a report revision increases.
        // Track the sources independently so those changes never cancel each other.
        let sources = (
            self.sessions.as_ref().map_or(0, |s| s.poll()),
            self.state.telemetry().map_or(0, |t| t.generation()),
        );
        if self.sources.replace(sources) != sources {
            self.version.set(self.version.get().wrapping_add(1));
        }
        self.version.get()
    }
    fn change(&self) {
        self.version.set(self.version.get().wrapping_add(1));
        agg_gui::animation::request_draw();
    }
    fn select(&self, key: Option<ProcessKey>) {
        self.state.select_process(key);
        self.selected.set(key);
        self.group.take();
        self.reset_actions();
        self.change();
    }
    fn reset_actions(&self) {
        self.confirm.set(None);
        self.reveal.borrow_mut().take();
        self.message.borrow_mut().clear();
    }
    fn refresh(&self) {
        let current = self.version();
        if self.revision.get() == Some(current) {
            return;
        }
        let snapshot = self.state.telemetry().and_then(|t| t.latest().cloned());
        if let Some(s) = &self.sessions {
            self.query.borrow_mut().logins = s.statuses();
        }
        self.query.borrow_mut().scale = self.state.process_scale();
        let rows = snapshot
            .as_ref()
            .and_then(|s| s.processes.value())
            .map(|table| self.query.borrow().entries(table))
            .unwrap_or_default();
        if self.revision.get().is_none() {
            if let Some(key) = self.state.selected_process() {
                self.scroll
                    .set(rows.iter().position(|row| row.key() == Some(key)));
            }
        }
        if let Some(table) = snapshot.as_ref().and_then(|s| s.processes.value()) {
            self.query
                .borrow_mut()
                .folded
                .retain(|k| table.get(k).is_some());
        }
        if let Some(turn) = self.turn.borrow_mut().as_mut() {
            turn.children = turn.branch.children(&rows);
        }
        if matches!(self.query.borrow().mode, 1 | 2) {
            let total = snapshot
                .as_ref()
                .and_then(|s| s.memory.total.value().copied());
            let motion = if self.state.replaying() {
                crate::settings::Motion::Off
            } else {
                self.state.settings().motion
            };
            self.usage
                .borrow_mut()
                .update(&rows, self.query.borrow().scale, total, motion);
        }
        self.group
            .borrow_mut()
            .take_if(|name| !rows.iter().any(|e| e.is_group(name)));
        *self.rows.borrow_mut() = rows;
        *self.latest.borrow_mut() = snapshot;
        self.revision.set(Some(current));
    }
    fn rotate(&self, branch: Branch, expanded: bool) {
        let mut turn = self.turn.borrow_mut();
        let to = f64::from(expanded);
        let from = turn
            .as_mut()
            .filter(|t| t.branch == branch)
            .map_or(1. - to, |t| t.arrow.tick());
        *turn = Some(Turn {
            branch,
            progress: from,
            arrow: Transition::navigation(from, to, self.state.settings().motion),
            children: 0..0,
        });
    }

    fn disclosure(
        &self,
        ctx: &mut dyn DrawCtx,
        r: Rect,
        color: Color,
        entry: &Entry,
        expanded: bool,
    ) {
        let progress = self
            .turn
            .borrow()
            .as_ref()
            .filter(|t| t.branch.matches(entry))
            .map_or(f64::from(expanded), |t| t.progress);
        ctx.save();
        ctx.translate(r.x + 13., r.y + r.height * 0.5);
        ctx.rotate(-progress * std::f64::consts::FRAC_PI_2);
        ctx.set_stroke_color(color);
        ctx.set_line_width(1.7);
        ctx.begin_path();
        ctx.move_to(-2., 4.);
        ctx.line_to(2., 0.);
        ctx.line_to(-2., -4.);
        ctx.stroke();
        ctx.restore();
    }

    fn toggle(&self, index: usize, col: usize) {
        match self.rows.borrow().get(index) {
            Some(Entry::Group(name, _)) => {
                let mut q = self.query.borrow_mut();
                if !q.collapsed.remove(name) {
                    q.collapsed.insert(name.clone());
                }
                self.rotate(Branch::Group(name.clone()), !q.is_collapsed(name));
                drop(q);
                self.select(None);
                self.group.replace(Some(name.clone()));
            }
            Some(Entry::Tree {
                key, branch: true, ..
            }) if col == 0 => {
                let mut q = self.query.borrow_mut();
                if !q.folded.remove(key) {
                    q.folded.insert(*key);
                }
                self.rotate(Branch::Tree(*key), !q.folded.contains(key));
                self.select(Some(*key));
            }
            Some(entry) => self.select(entry.key()),
            None => {}
        }
    }
}

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    let users = state.page() == crate::Page::Users;
    let view = state.browse();
    let mode = if users { 2 } else { view.process_mode.get() };
    let mut query = Query {
        users,
        hidden: state.hidden_pid(),
        mode,
        search: view.query(),
        ..Query::default()
    };
    if let Some((column, descending)) = view.sort.get() {
        query.sort = column;
        query.desc = descending;
    }
    // Another page may have chosen a process since the group was current.
    if state.selected_process().is_some() {
        view.process_group.take();
    }
    let browser = Rc::new(Browser {
        icons: icons::shared(state),
        turn: RefCell::default(),
        state: state.clone(),
        usage: RefCell::default(),
        motion: view
            .process_motion
            .get_or_init(|| {
                Rc::new(Presentation {
                    context: ranking::Switch::new(state.rank_context()),
                    ranking: ranking::Switch::new(state.rank_faults()),
                    ..Presentation::default()
                })
            })
            .clone(),
        sessions: users.then(|| inventory::Sessions::new(state)),
        query: RefCell::new(query),
        version: Cell::new(0),
        sources: Cell::default(),
        latest: RefCell::new(None),
        rows: RefCell::new(Vec::new()),
        revision: Cell::new(None),
        scroll: Rc::new(Cell::new(None)),
        selected: Cell::new(state.selected_process()),
        group: view.process_group.clone(),
        reveal_row: Rc::default(),
        reveal: RefCell::default(),
        confirm: Cell::new(None),
        message: RefCell::new(String::new()),
    });
    let b = browser.clone();
    let search = crate::ui::shortcuts::filter(state, fonts, "Filter by name, user or PID")
        .with_padding(7.)
        .on_change(move |s| {
            *b.usage.borrow_mut() = usage::Usage::default();
            b.query.borrow_mut().search = s.trim().to_lowercase();
            b.scroll.set(Some(0));
            b.select(None);
        })
        .with_name("process-search");
    let b = browser.clone();
    let grouping = ComboBox::new(
        ["All processes", "By type", "By user", "Process tree"]
            .map(|s| fonts.tr(s))
            .to_vec(),
        mode,
        fonts.ui.clone(),
    )
    .on_change(move |mode| {
        view.process_mode.set(mode);
        let mut q = b.query.borrow_mut();
        b.turn.borrow_mut().take();
        *b.usage.borrow_mut() = usage::Usage::default();
        q.mode = mode;
        q.collapsed.clear();
        b.scroll.set(Some(0));
        b.change();
    })
    .with_name("process-view");
    let count = reactive_count(&browser, fonts, |b, fonts| {
        let rows = b.rows.borrow();
        let shown = rows.iter().filter(|r| r.key().is_some()).count();
        let total = b.latest.borrow().as_ref().and_then(|s| {
            s.processes.value().map(|t| {
                t.len()
                    - usize::from(
                        b.state
                            .hidden_pid()
                            .and_then(|pid| t.live_by_pid(pid))
                            .is_some(),
                    )
            })
        });
        let text = match total {
            Some(_) if b.query.borrow().users => {
                if rows.len() - shown == 1 {
                    fonts.tr("1 group").into()
                } else {
                    format!("{} {}", rows.len() - shown, fonts.tr("groups"))
                }
            }
            None => fonts.tr("Listing unavailable").into(),
            Some(1) if shown == 1 => fonts.tr("1 row").into(),
            Some(n) if n == shown => format!("{shown} {}", fonts.tr("rows")),
            Some(n) => format!("{shown} {} {n} {}", fonts.tr("of"), fonts.tr("rows")),
        };
        Box::new(
            label(fonts, text, 13.)
                .with_dim(true)
                .with_ellipsis_if_clipped(true)
                .with_name("process-count"),
        )
    });
    let toolbar = if users {
        row().add(Box::new(label(fonts, fonts.tr("Process owners"), 16.)))
    } else {
        row().add(Box::new(
            SizedBox::new()
                .with_width(151.)
                .with_height(34.)
                .with_child(Box::new(grouping)),
        ))
    };
    // Keep the field still as filtering changes "539 rows" to "2 of 539 rows".
    // Size this slot once per font/language, not on every telemetry sample.
    let sample = if users {
        format!("8888 {}", fonts.tr("groups"))
    } else {
        format!("88888 {} 88888 {}", fonts.tr("of"), fonts.tr("rows"))
    };
    let width = [sample.as_str(), fonts.tr("Listing unavailable")]
        .into_iter()
        .map(|s| {
            label(fonts, s, 13.)
                .layout(agg_gui::Size::new(f64::MAX, 36.))
                .width
        })
        .fold(0., f64::max)
        .ceil();
    let count = SizedBox::new()
        .with_width(width)
        .with_height(34.)
        .with_child(count);
    let toolbar = toolbar.add_flex(Box::new(search), 1.).add(Box::new(count));
    let table = table(&browser, fonts);
    let info = properties::details(&browser, fonts);
    Box::new(
        column()
            .with_padding(12.)
            .add(Box::new(
                SizedBox::new()
                    .with_height(36.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_child(Box::new(toolbar.with_v_anchor(VAnchor::STRETCH))),
            ))
            .add_flex(table, 1.)
            .add(info),
    )
}

fn reactive_count(
    browser: &Rc<Browser>,
    fonts: &Fonts,
    render: fn(&Rc<Browser>, &Fonts) -> View,
) -> View {
    let (key, b, f) = (browser.clone(), browser.clone(), fonts.clone());
    Box::new(
        Rebuilder::new(
            move || key.version(),
            move || {
                b.refresh();
                render(&b, &f)
            },
        )
        .with_h_anchor(HAnchor::RIGHT)
        .with_v_anchor(VAnchor::CENTER),
    )
}

const USER_TITLES: [&str; 6] = ["User", "PID", "Status", "Processes", "CPU", "Memory"];
const TITLES: [&str; 6] = ["Name", "PID", "Status", "User", "CPU", "Memory"];
fn table(browser: &Rc<Browser>, fonts: &Fonts) -> View {
    let (rows, selection, click, sort, head, paint) = (
        browser.clone(),
        browser.clone(),
        browser.clone(),
        browser.clone(),
        browser.clone(),
        browser.clone(),
    );
    // Keep the shared process sort keys stable while placing PID after
    // the group-level measurements on Users.
    let users = browser.sessions.is_some();
    let fields = if users {
        [0, 2, 3, 4, 5, 1]
    } else {
        [0, 1, 2, 3, 4, 5]
    };
    let columns = fields.map(|field| match field {
        0 => TableColumn::remainder().at_least(140.).clip(true),
        1 => TableColumn::exact(82.),
        2 => TableColumn::exact(if users { 135. } else { 108. }),
        3 => TableColumn::exact(if users { 112. } else { 145. }),
        4 => TableColumn::exact(115.),
        _ => TableColumn::exact(129.),
    });
    let view = browser.state.browse();
    let offset = view.process_scroll.clone();
    let table = crate::theme::data_table()
        .scroll_offset_cell(offset.clone())
        .columns(columns.into())
        .sense_click(true)
        .scroll_to_row_cell(browser.scroll.clone())
        .header_height(actions::HEADER)
        .rows_provider(Box::new(move || {
            rows.refresh();
            TableRows::Homogeneous {
                count: rows.rows.borrow().len(),
                height: actions::ROW,
            }
        }))
        .selection_pred(Box::new(move |i| {
            selection
                .state
                .selected_process()
                .is_some_and(|k| selection.rows.borrow().get(i).and_then(Entry::key) == Some(k))
        }))
        .on_row_click(Box::new(move |row, col| click.toggle(row, col)))
        .keyboard(keyboard::control(browser))
        .header_click(Box::new(move |col, _, _| {
            let mut query = sort.query.borrow_mut();
            query.sort_by(fields[col]);
            view.sort.set(Some((query.sort, query.desc)));
            drop(query);
            sort.scroll.set(Some(0));
            sort.change();
            EventResult::Consumed
        }))
        .header_painter(Box::new(move |cell, ctx| {
            let q = head.query.borrow();
            let field = fields[cell.col];
            let active = field == q.sort;
            let mut rect = cell.rect;
            if active {
                let x = rect.x + rect.width - 14.;
                let y = rect.y + rect.height / 2.;
                let rise = if q.desc { 2. } else { -2. };
                ctx.set_stroke_color(cell.visuals.accent);
                ctx.set_line_width(1.7);
                ctx.begin_path();
                ctx.move_to(x - 4., y + rise);
                ctx.line_to(x, y - rise);
                ctx.line_to(x + 4., y + rise);
                ctx.stroke();
                rect.width -= 16.;
            }
            ctx.set_font(cell.font.clone());
            draw_text(
                ctx,
                rect,
                head.state.settings().language.text(
                    if field == 4 && head.state.settings().per_core {
                        "CPU / core"
                    } else {
                        if q.users {
                            USER_TITLES[field]
                        } else {
                            TITLES[field]
                        }
                    },
                ),
                field >= 4,
                if active {
                    cell.visuals.accent
                } else {
                    cell.visuals.text_color
                },
            );
        }))
        .cell_painter(Box::new(move |cell, ctx| {
            let progress = paint
                .turn
                .borrow()
                .as_ref()
                .filter(|t| t.children.contains(&cell.row))
                .map_or(1., |t| t.progress);
            let alpha = 0.22 + 0.78 * progress;
            if progress < 1. {
                ctx.save();
                ctx.set_global_alpha(alpha);
                ctx.translate(0., 4. * (1. - progress));
            }
            paint_cell(&paint, fields[cell.col], cell, ctx, alpha);
            if progress < 1. {
                ctx.restore();
            }
        }))
        .build(fonts.ui.clone());
    let v = current_visuals();
    Box::new(
        Container::new()
            .with_name("process-table")
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH)
            .with_background(v.window_fill)
            .with_border(v.separator, 1.)
            .with_corner_radius(7.)
            .with_padding(3.)
            .add(actions::host(browser, fonts, offset, Box::new(table))),
    )
}

pub(super) fn draw_text(ctx: &mut dyn DrawCtx, r: Rect, text: &str, right: bool, color: Color) {
    ctx.set_font_size(13.);
    ctx.set_fill_color(color);
    let text = agg_gui::widgets::table_clip_text_to_width(ctx, text, r.width - 18.);
    if let Some(m) = ctx.measure_text(&text) {
        let x = if right { r.width - m.width - 9. } else { 9. };
        ctx.fill_text(&text, r.x + x, r.y + m.centered_baseline_y(r.height));
    }
}

fn paint_cell(b: &Browser, field: usize, cell: &CellInfo<'_>, ctx: &mut dyn DrawCtx, alpha: f64) {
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
                        status.map_or("—", |s| b.state.settings().language.text(s)),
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
            let label = if q.mode == 1 {
                b.state.settings().language.text(name)
            } else {
                name.as_str()
            };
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
                b.state.settings().language.text(&totals.value(field)),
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
    let text = match field {
        0 => p.name.clone(),
        1 => p.key.pid.to_string(),
        2 => b
            .state
            .settings()
            .language
            .text(&format!("{:?}", p.status))
            .to_owned(),
        3 if b.sessions.is_some() => String::new(),
        3 => display(p.user.as_ref(), Clone::clone),
        4 => percent(p.cpu_pct.map(|v| v * b.state.process_scale())),
        _ => display(p.memory, format_bytes),
    };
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
    // Names supplied by the OS must be kept verbatim, even for an account
    // whose name coincides with a translatable status or placeholder.
    let text = if field >= 4 || (field == 3 && !p.user.is_value()) {
        b.state.settings().language.text(&text)
    } else {
        &text
    };
    draw_text(ctx, rect, text, field >= 4, color);
}
