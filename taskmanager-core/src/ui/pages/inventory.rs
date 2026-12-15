//! Virtualized, searchable snapshot tables. Only the report changes on refresh.
mod apps;
mod connections;
mod disk;
mod drivers;
mod host;
mod motion;
mod services;
mod sessions;
mod split;
mod startup;
mod switches;
pub(super) use sessions::Sessions;
mod visuals;
use super::{performance::fixed, processes::draw_text, *};
use crate::{
    language::Language,
    platform::inventory::{Report, Request, StartupSource},
    Page,
};
use agg_gui::{Button, EventResult, Rebuilder, Table, TableColumn, TableRows};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{self, Receiver, TryRecvError},
};

// Only translate controlled vocabulary. A process or file named "Running" stays intact.
fn cell_label(
    language: Language,
    request: Request,
    report: &Report,
    i: usize,
    column: usize,
) -> &str {
    let value = &report.rows[i][column];
    match (request, column) {
        (Request::Services | Request::Drivers, 1)
        | (Request::Connections | Request::Applications | Request::Downloads, 2) => {
            language.text(value)
        }
        (Request::Startup, 3) => startup::location(report, i, language),
        (Request::Startup, 1) => startup::account(report, i, language),
        _ => value,
    }
}

#[derive(Default)]
struct Listing {
    report: Report,
    stale: bool,
    visible: Vec<usize>,
    query: String,
    sort: Option<usize>,
    descending: bool,
    selected: Option<usize>,
    filter: usize,
    scope: Option<disk::Scope>,
}
impl Listing {
    fn filter(&mut self, request: Request, language: Language) {
        let status = |i| startup::status(&self.report, i);
        let account = |i| startup::account(&self.report, i, language).to_lowercase();
        let modules = if request == Request::Drivers && !self.query.is_empty() {
            drivers::module_names(&self.report)
        } else {
            Default::default()
        };
        self.visible = self
            .report
            .rows
            .iter()
            .enumerate()
            .filter(|&(i, r)| {
                let matches = match (request, self.filter) {
                    (Request::Downloads, _) => {
                        self.scope.is_none_or(|key| key.includes(&self.report, r))
                    }
                    (Request::Applications, 1) => self
                        .report
                        .apps
                        .get(i)
                        .is_some_and(|a| a.revision.is_some()),
                    (Request::Applications, 2) => r[2] == "System" || r[2] == "Utilities",
                    (Request::Drivers, n) => drivers::matches(&self.report, i, n),
                    (Request::Startup, n) if n > 0 && self.report.startup_sources.is_some() => self
                        .report
                        .startup_sources
                        .as_ref()
                        .and_then(|sources| sources.get(i))
                        .is_some_and(|source| Some(source) == StartupSource::ALL.get(n - 1)),
                    (Request::Startup, 1) => status(i) == "Enabled",
                    (Request::Startup, 2) => status(i) == "Disabled",
                    (Request::Startup, 3) => status(i) == "Unavailable",
                    (Request::Startup, 4) => {
                        self.report.startup.get(&r[3]).is_some_and(|s| s.editable)
                    }
                    (Request::Services, 1) => r[1] == "Running",
                    (Request::Services, 2) => r[1] != "Running",
                    (Request::Connections, n) => crate::platform::inventory::sockets::matches(r, n),
                    _ => true,
                };
                matches
                    && (self.query.is_empty()
                        || (request == Request::Connections
                            && connections::search(&self.report, i, &self.query))
                        || (request == Request::Drivers
                            && drivers::search(&self.report, i, &self.query, &modules))
                        || (request == Request::Applications
                            && self.report.apps.get(i).is_some_and(|app| {
                                app.publisher.to_lowercase().contains(&self.query)
                                    || app
                                        .package
                                        .as_ref()
                                        .is_some_and(|id| id.to_lowercase().contains(&self.query))
                                    || app.identifier.to_lowercase().contains(&self.query)
                            }))
                        || (request == Request::Startup
                            && startup::search(&self.report, i, language, &self.query))
                        || (request == Request::Services
                            && services::description(&self.report, i, language)
                                .to_lowercase()
                                .contains(&self.query))
                        || r.iter().enumerate().any(|(col, cell)| {
                            let shown = cell_label(language, request, &self.report, i, col);
                            cell.to_lowercase().contains(&self.query)
                                || (shown != cell && shown.to_lowercase().contains(&self.query))
                        }))
            })
            .map(|(i, _)| i)
            .collect();
        if let Some(col) = self.sort {
            let rows = &self.report.rows;
            let size = matches!(
                (request, col),
                (Request::Downloads, 1) | (Request::Volumes, 1 | 2)
            );
            if request == Request::Connections && col >= 3 {
                connections::sort(&self.report, &mut self.visible, col);
            } else if request == Request::Drivers && col >= 3 {
                drivers::sort(&self.report, &mut self.visible, col);
            } else if size {
                self.visible.sort_by_key(|&i| {
                    if request == Request::Downloads {
                        self.report.file_sizes.get(i).copied().unwrap_or_default()
                    } else {
                        self.report
                            .capacity
                            .get(&rows[i][3])
                            .map_or(0, |&(used, total)| {
                                if col == 1 {
                                    used
                                } else {
                                    total.saturating_sub(used)
                                }
                            })
                    }
                });
            } else if request == Request::Applications && col == 1 {
                self.visible
                    .sort_by_key(|&i| self.report.apps.get(i).and_then(|a| a.size));
            } else if request == Request::Startup && col == 0 {
                self.visible.sort_by_key(|&i| language.text(status(i)));
            } else if request == Request::Startup && col == 2 {
                self.visible.sort_by_cached_key(|&i| account(i));
            } else if request == Request::Services && col == 4 {
                self.visible
                    .sort_by_key(|&i| rows[i][2].parse::<u32>().unwrap_or_default());
            } else if request == Request::Services && col == 2 {
                self.visible.sort_by_cached_key(|&i| {
                    services::description(&self.report, i, language).to_lowercase()
                });
            } else {
                let col = if request == Request::Startup {
                    col - 1
                } else {
                    col
                };
                self.visible
                    .sort_by_cached_key(|&i| rows[i][col].to_lowercase());
            }
            if self.descending {
                self.visible.reverse();
            }
        }
        if !self.selected.is_some_and(|i| self.visible.contains(&i)) {
            self.selected = if matches!(request, Request::Drivers | Request::Connections) {
                self.visible.first().copied()
            } else if request == Request::Applications {
                self.visible
                    .iter()
                    .copied()
                    .find(|&i| {
                        self.report
                            .apps
                            .get(i)
                            .is_some_and(|a| a.revision.is_some())
                    })
                    .or_else(|| self.visible.first().copied())
            } else {
                None
            };
        }
    }
}
type Pending = Receiver<Result<Report, String>>;
struct Browser {
    schedule: Rc<motion::Schedule>,
    view: Rc<crate::state::Browse>,
    state: AppState,
    request: Cell<Request>,
    pending: RefCell<Option<Pending>>,
    startup: startup::Control,
    host: host::Control,
    jobs: services::Control,
    switches: switches::Switches,
    apps: apps::Control,
    drivers: drivers::Control,
    selection: split::Selection,
    reveal: split::FilterReveal,
    highlights: [RefCell<Option<crate::ui::instruments::transition::Transition>>;
        StartupSource::ALL.len() + 1],
    rings: Cell<visuals::Rings>,
    shares: [RefCell<Option<crate::ui::instruments::Needle>>; StartupSource::ALL.len() + 1],
    loading: Cell<Option<web_time::Instant>>,
    replay_sample: Cell<Option<(Request, Option<usize>)>>,
    data: RefCell<Listing>,
    version: Cell<u64>,
    scroll: Rc<Cell<Option<usize>>>,
    category: Rc<Cell<usize>>,
}
impl Browser {
    fn change(&self) {
        self.version.set(self.version.get() + 1);
        agg_gui::animation::request_draw();
    }
    fn update(&self, edit: impl FnOnce(&mut Listing)) {
        self.drivers.clear();
        self.selection.clear();
        self.startup.confirm.set(false);
        self.jobs.confirm.set(None);
        self.apps.reset();
        let mut data = self.data.borrow_mut();
        let by_source = data.report.startup_sources.is_some();
        let previous = data.filter;
        edit(&mut data);
        let sources = data.report.startup_sources.is_some();
        if by_source != sources {
            data.filter = self.view.filter(sources);
        }
        self.view.category.set((data.filter, sources));
        self.view
            .sort
            .set(data.sort.map(|col| (col, data.descending)));
        self.category.set(data.filter);
        let changed = previous != data.filter
            && matches!(self.request.get(), Request::Startup | Request::Services);
        let old = std::mem::take(&mut data.visible);
        data.filter(self.request.get(), self.state.settings().language);
        if changed {
            self.reveal
                .start(&old, &data.visible, self.state.settings().motion);
            use crate::ui::instruments::transition::Transition;
            for slot in [previous, data.filter].into_iter().filter(|&n| n != 0) {
                let mut fade = self.highlights[slot].borrow_mut();
                let from = fade
                    .as_mut()
                    .map_or(f64::from(previous == slot), Transition::tick);
                *fade = Some(Transition::navigation(
                    from,
                    f64::from(data.filter == slot),
                    self.state.settings().motion,
                ));
            }
        } else {
            self.reveal.clear();
        }
        self.scroll.set(Some(0));
        self.change();
    }
    fn load(&self, request: Request) {
        if self.pending.borrow().is_some() {
            return;
        }
        if self.state.replaying() {
            self.request.set(request);
            self.poll();
            return;
        }
        let Some(service) = self.state.services() else {
            return;
        };
        self.host.result.set(None);
        self.apps.clear_marks();
        let (send, recv) = mpsc::channel();
        *self.pending.borrow_mut() = Some(recv);
        let changed = self.request.replace(request) != request;
        self.loading.set(Some(agg_gui::clock::now()));
        self.drivers.clear();
        self.selection.clear();
        self.startup.confirm.set(false);
        self.jobs.confirm.set(None);
        self.apps.reset();
        if changed {
            self.update(|d| *d = Listing::default());
        }
        self.data.borrow_mut().report.note = "Reading inventory…".into();
        self.change();
        service.request_inventory(request, send);
        self.poll();
    }
    fn poll(&self) -> u64 {
        self.drivers.poll(self);
        host::poll(self);
        self.selection.poll(&self.schedule.layout);
        self.reveal
            .poll(self.state.settings().motion, &self.schedule.layout);
        if self.state.replaying() {
            let request = self.request.get();
            let report = self.state.recorded_report(request);
            let key = (request, report.as_ref().map(|(i, _)| *i));
            if self.replay_sample.replace(Some(key)) != Some(key) {
                self.apps.clear_marks();
                if request == Request::Downloads {
                    // Folder indices only identify a folder within one scan.
                    if key.1 != Some(self.view.scan_index.get()) {
                        self.view.scope.set(None);
                    }
                    if let Some(i) = key.1 {
                        self.view.scan_index.set(i);
                    }
                }
                self.update(|d| {
                    d.stale = false;
                    d.selected = None;
                    d.scope = self.view.scope.get();
                    d.report = if let Some((i, report)) = report {
                        let mut copy = report.as_ref().clone();
                        copy.note = format!("Sample {}   ·   {}", i + 1, copy.note);
                        copy
                    } else {
                        Report {
                            note: "No report at this point in the recording".into(),
                            ..Report::default()
                        }
                    };
                });
            }
            return self.version.get();
        }
        let result = self.pending.borrow().as_ref().map(Receiver::try_recv);
        match result {
            Some(Err(TryRecvError::Empty)) => {
                agg_gui::animation::request_draw_after(std::time::Duration::from_millis(80))
            }
            Some(value) => {
                self.pending.borrow_mut().take();
                self.loading.set(None);
                let result = value.unwrap_or_else(|_| Err("Inventory worker stopped".into()));
                if self.apps.removing.replace(false) {
                    apps::finish(self, result);
                    return self.version.get();
                }
                if let Ok(report) = &result {
                    self.switches.refresh(
                        self.request.get(),
                        &self.data.borrow(),
                        report,
                        self.state.settings().motion,
                    );
                }
                if self.jobs.pending.take() {
                    services::finish(self, result);
                    return self.version.get();
                }
                if self.startup.applying.take() {
                    startup::finish(self, result);
                    return self.version.get();
                }
                // Keep the last successful snapshot when a refresh fails. A
                // failed read is not a new empty inventory in Flight Recorder.
                let report = match result {
                    Ok(report) => report,
                    Err(note) => {
                        let mut d = self.data.borrow_mut();
                        d.stale = !d.report.rows.is_empty();
                        d.report.note = if d.stale {
                            let lang = self.state.settings().language;
                            format!(
                                "{} · {}",
                                lang.text("Refresh failed. Showing previous results."),
                                lang.text(&note)
                            )
                        } else {
                            note
                        };
                        self.change();
                        return self.version.get();
                    }
                };
                self.state.capture_report(self.request.get(), &report);
                let mut d = self.data.borrow_mut();
                d.selected = d.selected.and_then(|i| {
                    let row = d.report.rows.get(i)?;
                    // Session navigation starts at the first record of each
                    // fresh report. Keep the current record until it arrives.
                    if self.request.get() == Request::Sessions {
                        return None;
                    }
                    if self.request.get() == Request::Services {
                        // A refresh may observe an independent stop or restart.
                        // Preserve the selection only, never the old confirmation.
                        return services::unique(&report, row);
                    }
                    let socket = d.report.sockets.get(i);
                    report.rows.iter().enumerate().position(|(j, candidate)| {
                        candidate == row && socket == report.sockets.get(j)
                    })
                });
                self.apps.clear_marks();
                self.drivers.clear();
                self.selection.clear();
                d.stale = false;
                if d.report.startup_sources.is_some() != report.startup_sources.is_some() {
                    let sources = report.startup_sources.is_some();
                    d.filter = self.view.filter(sources);
                    self.view.category.set((d.filter, sources));
                    self.category.set(d.filter);
                    for fade in &self.highlights {
                        fade.replace(None);
                    }
                }
                self.reveal.clear();
                d.report = report;
                d.filter(self.request.get(), self.state.settings().language);
                self.change();
            }
            None => {}
        }
        self.version.get()
    }
}

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    let (key, s, f) = (state.clone(), state.clone(), fonts.clone());
    Box::new(
        Rebuilder::new(
            move || u64::from(key.services().is_some()),
            move || {
                if !s.replaying() && s.services().is_none() {
                    return Box::new(label(&f, f.tr("Waiting for system services…"), 15.));
                }
                browser(&s, &f)
            },
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH),
    )
}
fn listing(state: &AppState, request: Request) -> Rc<Browser> {
    // Secondary reports have no search bar of their own. A user name
    // filter must not hide login sessions, nor a file query hide volumes.
    let view = match request {
        Request::Sessions | Request::Volumes => Rc::default(),
        _ => state.browse(),
    };
    let sort = view.sort.get();
    let filter = view.filter(false);
    Rc::new(Browser {
        schedule: Rc::default(),
        state: state.clone(),
        request: Cell::new(request),
        pending: RefCell::default(),
        startup: Default::default(),
        host: Default::default(),
        jobs: Default::default(),
        switches: Default::default(),
        apps: Default::default(),
        drivers: Default::default(),
        selection: Default::default(),
        reveal: Default::default(),
        highlights: Default::default(),
        rings: Default::default(),
        shares: Default::default(),
        loading: Default::default(),
        replay_sample: Cell::default(),
        data: RefCell::new(Listing {
            query: view.query(),
            filter,
            descending: sort.is_some_and(|(_, desc)| desc),
            sort: sort.map(|(col, _)| col).or(match request {
                Request::Startup => Some(1),
                Request::Volumes | Request::Downloads => None,
                _ => Some(0),
            }),
            ..Default::default()
        }),
        version: Cell::new(0),
        scroll: Rc::default(),
        category: Rc::new(Cell::new(filter)),
        view,
    })
}
fn browser(state: &AppState, fonts: &Fonts) -> View {
    use Request::*;
    let request = match state.page() {
        Page::StartupApps => Startup,
        Page::Services => Services,
        Page::Drivers => Drivers,
        Page::InstalledApps => Applications,
        Page::Connections => Connections,
        _ => Volumes,
    };
    if request == Volumes {
        return disk::build(state, fonts);
    }
    let b = listing(state, request);
    b.load(request);
    motion::wrap(b.clone(), content(b, state, fonts, request))
}

fn content(b: Rc<Browser>, state: &AppState, fonts: &Fonts, request: Request) -> View {
    use Request::*;
    let search = b.clone();
    let mut toolbar = row().with_v_anchor(VAnchor::STRETCH).add_flex(
        Box::new(
            crate::ui::shortcuts::filter(state, fonts, "Search all columns")
                .with_padding(7.)
                .on_change(move |s| search.update(|d| d.query = s.trim().to_lowercase()))
                .with_name("inventory-search"),
        ),
        1.,
    );
    if matches!(request, Startup | Services) || request == Applications && !state.replaying() {
        let (owner, key, f) = (b.clone(), b.clone(), fonts.clone());
        let menu = Rebuilder::new(
            move || u64::from(key.data.borrow().report.startup_sources.is_some()),
            move || {
                let options = match request {
                    Startup => startup::options(&owner),
                    Services => vec!["All jobs", "Running", "Other jobs"],
                    _ => vec!["All apps", "Removable", "System"],
                };
                let filter = owner.clone();
                Box::new(
                    agg_gui::SizedBox::new()
                        .with_width(145.)
                        .with_height(34.)
                        .with_v_anchor(VAnchor::CENTER)
                        .with_child(Box::new(
                            agg_gui::ComboBox::new(
                                options.into_iter().map(|s| f.tr(s)).collect(),
                                owner.category.get(),
                                f.ui.clone(),
                            )
                            .with_v_anchor(VAnchor::CENTER)
                            .with_name("inventory-filter")
                            .with_selected_cell(owner.category.clone())
                            .on_change(move |v| filter.update(|d| d.filter = v)),
                        )),
                )
            },
        )
        .with_v_anchor(VAnchor::CENTER);
        toolbar = toolbar.add(Box::new(menu));
    }
    if request == Startup {
        if let Some(button) = host::button(&b, fonts) {
            toolbar = toolbar.add(button);
        }
    }
    if !state.replaying() {
        let refresh = b.clone();
        toolbar = toolbar.add(Box::new(
            Button::new(fonts.tr("Refresh"), fonts.ui.clone())
                .with_v_anchor(VAnchor::CENTER)
                .on_click(move || refresh.load(refresh.request.get()))
                .with_name("inventory-refresh"),
        ));
    }
    if request == Applications {
        return apps::build(b, fonts, Box::new(toolbar));
    }
    let (key, summary, f) = (b.clone(), b.clone(), fonts.clone());
    let stats = Rebuilder::new(
        revision_of(move || (key.poll(), key.state.settings().motion)),
        move || visuals::overview(&summary, &f),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    if matches!(request, Drivers | Connections) {
        return split::build(b, fonts, Box::new(toolbar), Box::new(stats));
    }
    let (key, detail, f) = (b.clone(), b.clone(), fonts.clone());
    let info = Rebuilder::new(
        move || key.version.get(),
        move || {
            if detail.request.get() == Services {
                services::details(&detail, &f)
            } else {
                startup::details(&detail, &f)
            }
        },
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    Box::new(
        column()
            .with_padding(14.)
            .add(fixed(36., Box::new(toolbar)))
            .add(fixed(76., Box::new(stats)))
            .add_flex(table(b, fonts), 1.)
            .add(fixed(107., Box::new(info))),
    )
}

fn table(b: Rc<Browser>, fonts: &Fonts) -> View {
    let (rows, click, sort, head) = (b.clone(), b.clone(), b.clone(), b.clone());
    let language = fonts.language;
    let mono = fonts.mono.clone();
    let split_view = matches!(b.request.get(), Request::Drivers | Request::Connections);
    let host = b.clone();
    let drivers_page = b.request.get() == Request::Drivers;
    let table = Table::builder()
        .fade_color(if drivers_page {
            crate::theme::visuals(true).window_fill
        } else {
            current_visuals().window_fill
        })
        .columns(if b.request.get() == Request::Connections {
            connections::columns()
        } else if b.request.get() == Request::Drivers {
            drivers::columns()
        } else if b.request.get() == Request::Services {
            vec![
                TableColumn::exact(222.).clip(true),
                TableColumn::exact(155.).clip(true),
                TableColumn::remainder().at_least(190.).clip(true),
                TableColumn::exact(132.).clip(true),
                TableColumn::exact(76.).clip(true),
            ]
        } else if b.request.get() == Request::Startup {
            vec![
                TableColumn::exact(136.),
                TableColumn::remainder().at_least(110.).clip(true),
                TableColumn::exact(118.),
                TableColumn::remainder().at_least(110.).clip(true),
            ]
        } else {
            vec![
                TableColumn::exact(234.).clip(true),
                TableColumn::exact(132.).clip(true),
                TableColumn::exact(130.).clip(true),
                TableColumn::remainder().at_least(170.).clip(true),
            ]
        })
        .scroll_offset_cell(b.jobs.offset.clone())
        .striped(!split_view || drivers_page)
        .sense_click(true)
        .scroll_to_row_cell(b.scroll.clone())
        .header_height(35.)
        .rows_provider(Box::new(move || TableRows::Homogeneous {
            count: rows.data.borrow().visible.len(),
            height: if split_view { 49. } else { 31. },
        }))
        .on_row_click(Box::new(move |i, col| {
            let mut d = click.data.borrow_mut();
            if split_view {
                click.drivers.clear();
            }
            click.selection.select(&click, &d, i);
            d.selected = d.visible.get(i).copied();
            click.startup.confirm.set(
                click.request.get() == Request::Startup
                    && col == 0
                    && startup::editable(&click, &d),
            );
            click
                .jobs
                .confirm
                .set(if click.request.get() == Request::Services && col == 1 {
                    d.selected
                        .and_then(|i| services::actions(&click, &d, i).first().copied())
                } else {
                    None
                });
            click.change();
        }))
        .header_click(Box::new(move |col, _, _| {
            sort.update(|d| {
                d.descending = d.sort == Some(col) && !d.descending;
                d.sort = Some(col);
            });
            EventResult::Consumed
        }))
        .header_painter(Box::new(move |cell, ctx| {
            let d = head.data.borrow();
            let active = d.sort == Some(cell.col);
            split::header(
                head.request.get(),
                cell,
                ctx,
                language,
                active,
                d.descending,
                d.report.startup_sources.is_some(),
            );
        }))
        .cell_painter(Box::new(move |cell, ctx| {
            let d = b.data.borrow();
            let Some(&i) = d.visible.get(cell.row) else {
                return;
            };
            ctx.set_font(cell.font.clone());
            if b.request.get() == Request::Connections {
                return connections::paint(&b, &d, i, cell, ctx, &mono);
            }
            if b.request.get() == Request::Drivers {
                return drivers::paint(&b, &d, i, cell, ctx, language);
            }
            split::highlight(&b, &d, i, cell, ctx);
            if b.request.get() == Request::Services && cell.col == 1 {
                return services::paint(&b, &d, i, cell, ctx, language);
            }
            if b.request.get() == Request::Services && cell.col == 4 {
                return draw_text(
                    ctx,
                    cell.rect,
                    &d.report.rows[i][2],
                    false,
                    b.reveal.ink(cell.row, cell.visuals.text_color),
                );
            }
            if b.request.get() == Request::Services && cell.col == 2 {
                return draw_text(
                    ctx,
                    cell.rect,
                    services::description(&d.report, i, language),
                    false,
                    b.reveal.ink(cell.row, cell.visuals.text_color),
                );
            }
            let col = if b.request.get() == Request::Startup {
                if cell.col == 0 {
                    return startup::paint(&b, &d, i, cell, ctx, language);
                }
                if startup::paint_file(&b, &d, i, cell, ctx) {
                    return;
                }
                cell.col - 1
            } else {
                cell.col
            };
            let text = &d.report.rows[i][col];
            let color = if matches!(
                text.to_lowercase().as_str(),
                "running" | "loaded" | "listen" | "established"
            ) {
                ink(Channel::Cpu)
            } else {
                cell.visuals.text_color
            };
            let text = cell_label(language, b.request.get(), &d.report, i, col);
            draw_text(ctx, cell.rect, text, false, b.reveal.ink(cell.row, color));
        }))
        .build(fonts.ui.clone());
    let view: View = if host.request.get() == Request::Services {
        services::with_menu(Box::new(table), host, fonts)
    } else {
        Box::new(table)
    };
    let content = column().add_flex(view, 1.);
    if drivers_page {
        drivers::panel(content)
    } else {
        card(content)
    }
}

fn paint_switch(
    ctx: &mut dyn agg_gui::DrawCtx,
    rect: &mut agg_gui::Rect,
    t: f64,
    v: &agg_gui::theme::Visuals,
) {
    let x = rect.x + 9.;
    let y = rect.y + (rect.height - 16.) / 2.;
    for (left, bottom, w, h, color) in [
        (x, y, 30., 16., v.text_dim.with_alpha(0.36)),
        (x, y, 30., 16., ink(Channel::Cpu).with_alpha(t as f32)),
        (x + 2. + 14. * t, y + 2., 12., 12., v.window_fill),
    ] {
        ctx.begin_path();
        ctx.rounded_rect(left, bottom, w, h, h / 2.);
        ctx.set_fill_color(color);
        ctx.fill();
    }
    rect.x += 38.;
    rect.width -= 38.;
}
