//! Disk Space keeps independent volume and file reports. A completed scan
//! replaces the current map only after its worker sends the whole report.
mod drawer;
mod filters;
mod scope;
mod sidebar;
use super::*;
pub(super) use crate::state::DiskScope as Scope;
use crate::ui::SecondaryButton as _;
use crate::{
    format::format_bytes,
    platform::disk::{kind, Event, Job, Target, KINDS},
    ui::instruments::{
        file_map::{type_color, File, FileMap, MapLayout},
        Display,
    },
};
use agg_gui::ComboBox;
use sidebar::{capacity_list, sidebar};
use std::time::Duration;

#[derive(Default)]
enum ScanNote {
    #[default]
    Idle,
    Message(String),
    Failed(String),
    Progress {
        root: String,
        files: u64,
        bytes: u64,
        errors: u64,
    },
}

impl ScanNote {
    fn text(&self, lang: Language) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Message(text) => lang.text(text).into(),
            Self::Failed(e) => format!("{} · {e}", lang.text("Scan failed")),
            Self::Progress {
                root,
                files,
                bytes,
                errors,
            } => format!(
                "{} · {files} {} · {} · {errors} {} · {root}",
                lang.text("Scanning"),
                lang.text("files"),
                format_bytes(*bytes),
                lang.text("errors")
            ),
        }
    }
}

pub(super) struct Disk {
    drawer: RefCell<drawer::Motion>,
    history_slide: Rc<RefCell<navigation::Slide>>,
    sidebar_max: Rc<Cell<f64>>,
    history_anchor: Cell<Option<f64>>,
    volumes: Rc<Browser>,
    files: Rc<Browser>,
    selected: Rc<Cell<usize>>,
    follow_scan: Cell<bool>,
    started: Cell<web_time::Instant>,
    treemap: Rc<Cell<bool>>,
    geometry: MapLayout,
    search: Rc<RefCell<String>>,
    expanded: Rc<Cell<bool>>,
    group: Rc<Cell<usize>>,
    focus: Cell<Option<(u64, usize)>>,
    target: RefCell<Option<Target>>,
    job: RefCell<Option<Job>>,
    note: RefCell<ScanNote>,
    revision: Cell<u64>,
}
impl Disk {
    fn change(&self) {
        self.revision.set(self.revision.get() + 1);
        agg_gui::animation::request_draw();
    }
    fn state(&self) -> &AppState {
        &self.files.state
    }
    fn busy(&self) -> bool {
        self.job.borrow().is_some()
    }
    fn start(&self, target: Target) {
        if self.busy() {
            return;
        }
        let Some(service) = self.state().services() else {
            return;
        };
        match service.start_scan(target) {
            Ok(job) => {
                self.started.set(agg_gui::clock::now());
                *self.job.borrow_mut() = Some(job);
                *self.note.borrow_mut() = ScanNote::Message("Preparing scan…".into());
                self.poll();
            }
            Err(e) => *self.note.borrow_mut() = ScanNote::Message(e),
        }
        self.change();
    }
    fn stop(&self) {
        self.job.borrow_mut().take();
        *self.note.borrow_mut() = ScanNote::Message("Scan stopped".into());
        self.change();
    }
    // A scan can finish before the asynchronous volume list. Follow its
    // deepest enclosing mount until the user explicitly chooses another one.
    fn sync_volume(&self) {
        if !self.follow_scan.get() {
            return;
        }
        let files = self.files.data.borrow();
        let Some(scan) = files.report.scan.as_ref() else {
            return;
        };
        if let Some(i) = scope::mount(&scan.root, &self.volumes.data.borrow().report.rows) {
            self.selected.set(i);
        }
    }
    fn show(&self, target: Target, report: Report, index: usize, scope: Option<Scope>) {
        self.files.view.scan_index.set(index);
        self.files.view.scope.set(scope);
        self.follow_scan.set(true);
        self.geometry.reset();
        self.note.take();
        *self.target.borrow_mut() = Some(target);
        self.files.update(|d| {
            d.selected = None;
            d.scope = scope;
            d.report = report;
        });
        self.sync_volume();
        self.change();
    }
    fn restore(&self, index: usize, scope: Option<Scope>) {
        let scan = self.state().diagnostics().scans.get(index).cloned();
        if let Some(scan) = scan {
            self.history_slide.borrow_mut().changed();
            self.show(scan.target, scan.report, index, scope)
        }
    }
    fn poll(&self) {
        let previous = self.volumes.version.get();
        let sample = self.files.replay_sample.get();
        let volumes = self.volumes.poll();
        self.files.poll();
        if sample != self.files.replay_sample.get() {
            self.geometry.reset();
            self.follow_scan.set(true);
        }
        if previous != volumes || sample != self.files.replay_sample.get() {
            self.sync_volume();
        }
        loop {
            let Some(value) = self.job.borrow().as_ref().map(|j| j.updates.try_recv()) else {
                break;
            };
            match value {
                Err(TryRecvError::Empty) => {
                    agg_gui::animation::request_draw_after(Duration::from_millis(100));
                    break;
                }
                Ok(Event::Progress {
                    root,
                    files,
                    bytes,
                    errors,
                }) => {
                    *self.note.borrow_mut() = ScanNote::Progress {
                        root,
                        files,
                        bytes,
                        errors,
                    };
                    self.change();
                    continue;
                }
                Ok(Event::Done(scan)) => {
                    self.state()
                        .capture_report(Request::Downloads, &scan.report);
                    let mut history = self.state().diagnostics();
                    history.scans.push_front(scan.as_ref().clone());
                    history.scans.truncate(10);
                    drop(history);
                    // All indices have shifted. Start on the new result.
                    self.history_anchor.take();
                    self.history_slide.take();
                    self.files.view.disk_sidebar.set(0.);
                    self.show(scan.target, scan.report, 0, None);
                }
                Ok(Event::Cancelled) => {
                    self.note.take();
                }
                Ok(Event::Failed(e)) => *self.note.borrow_mut() = ScanNote::Failed(e),
                Err(TryRecvError::Disconnected) => {
                    *self.note.borrow_mut() =
                        ScanNote::Message("Scanner stopped unexpectedly".into())
                }
            }
            self.job.borrow_mut().take();
            self.change();
        }
    }
    fn version(&self) -> u64 {
        self.revision.get() + self.volumes.version.get() + self.files.version.get()
    }
}

pub(super) fn new(s: &AppState) -> Rc<Disk> {
    let view = s.browse();
    let disk = Rc::new(Disk {
        drawer: RefCell::default(),
        history_slide: Rc::default(),
        sidebar_max: Rc::default(),
        history_anchor: Cell::default(),
        volumes: listing(s, Request::Volumes),
        files: listing(s, Request::Downloads),
        selected: Rc::default(),
        follow_scan: Cell::new(true),
        started: Cell::new(agg_gui::clock::now()),
        treemap: view.treemap.clone(),
        geometry: MapLayout::default(),
        search: view.search.clone(),
        expanded: view.expanded.clone(),
        group: view.disk_group.clone(),
        focus: Cell::default(),
        target: RefCell::default(),
        job: RefCell::default(),
        note: RefCell::default(),
        revision: Cell::default(),
    });
    disk.volumes.load(Request::Volumes);
    if s.replaying() {
        disk.poll();
    } else if !s.diagnostics().scans.is_empty() {
        // The history is only mutated by a completed scan or Clear. Both
        // invalidate a scope before its folder index can refer to new data.
        disk.restore(view.scan_index.get(), view.scope.get());
    } else if s.services().is_some_and(|p| p.is_demo()) {
        disk.start(Target::Root("/".into()));
    }
    disk
}

pub(super) fn build(disk: Rc<Disk>, f: &Fonts) -> View {
    let (key, copy, fonts) = (disk.clone(), disk.clone(), f.clone());
    let actions = Rebuilder::new(
        move || {
            // Process completions before laying out both the toolbar and map.
            key.poll();
            key.volumes.version.get() * 2 + u64::from(key.busy())
        },
        move || fixed(34., toolbar(&copy, &fonts)),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    let content = drawer::Drawer::new(disk.clone(), f);
    let options = filters::build(disk, f);
    Box::new(
        column()
            .with_padding(12.)
            .with_gap(8.)
            .add(fixed(34., Box::new(actions)))
            .add(fixed(34., options))
            .add_flex(Box::new(content), 1.),
    )
}

fn toolbar(disk: &Rc<Disk>, f: &Fonts) -> View {
    let v = disk.volumes.data.borrow();
    let mut bar = row().with_v_anchor(VAnchor::STRETCH);
    let mut names: Vec<_> = v
        .report
        .rows
        .iter()
        .map(|r| format!("{}   ·   {}", r[0], r[3]))
        .collect();
    if names.is_empty() {
        names.push(v.report.note.clone());
    }
    let selected = disk.selected.get().min(names.len() - 1);
    disk.selected.set(selected);
    let choose = disk.clone();
    let volume = ComboBox::new(names, selected, f.ui.clone())
        .with_h_anchor(HAnchor::STRETCH)
        .with_selected_cell(disk.selected.clone())
        .with_v_anchor(VAnchor::CENTER)
        .with_name("disk-volume")
        .on_change(move |v| {
            choose.follow_scan.set(false);
            choose.selected.set(v);
            choose.change();
        });
    bar = bar.add_flex(Box::new(volume), 1.);
    if disk.state().replaying() {
        let d = disk.clone();
        return Box::new(
            bar.add(Box::new(
                Button::new(f.tr("Recorded scan"), f.ui.clone())
                    .with_name("Recorded scan")
                    .on_click(move || {
                        d.expanded.set(!d.expanded.get());
                        d.change();
                    }),
            )),
        );
    }
    let action = |title: &str, id: &str, run: fn(&Disk)| {
        let d = disk.clone();
        Box::new(
            Button::new(f.tr(title), f.ui.clone())
                .with_name(id)
                .with_v_anchor(VAnchor::CENTER)
                .on_click(move || run(&d)),
        )
    };
    if disk.busy() {
        return Box::new(bar.add(action("Stop", "disk-stop", Disk::stop)));
    }
    if !v.report.rows.is_empty() {
        bar = bar.add(Box::new(
            action("Start", "disk-start", |d| {
                let path = d
                    .volumes
                    .data
                    .borrow()
                    .report
                    .rows
                    .get(d.selected.get())
                    .map(|r| r[3].clone());
                if let Some(path) = path {
                    d.start(Target::Root(path.into()));
                }
            })
            .with_tooltip(f.tr("Scan the selected volume")),
        ));
    }
    if disk.state().services().is_some_and(|p| !p.is_demo()) {
        bar = bar.add(action("Folder…", "disk-folder", |d| {
            d.start(Target::Choose)
        }));
    }
    bar = bar
        .add(action("Scan Downloads", "Scan Downloads", |d| {
            d.start(Target::Downloads)
        }))
        .add(action("Refresh", "inventory-refresh", |d| {
            let target = d.target.borrow().clone();
            d.volumes.load(Request::Volumes);
            if let Some(target) = target {
                d.start(target);
            }
        }));
    Box::new(bar)
}

fn groups(disk: &Disk, d: &Listing, f: &Fonts) -> Vec<File> {
    let Some(s) = d.report.scan.as_ref() else {
        return Vec::new();
    };
    let mut items = vec![];
    let mut add = |index: usize, name: &str, bytes: u64, kind: usize| {
        if bytes == 0 || !name.to_lowercase().contains(&d.query) {
            return;
        }
        items.push(File {
            index,
            name: name.to_owned(),
            detail: format!("{}   ·   {}", format_bytes(bytes), name),
            bytes,
            kind,
            selected: disk.focus.get() == Some((disk.files.version.get(), index)),
        });
    };
    if disk.group.get() == 1 {
        for (i, &bytes) in s.types.iter().enumerate() {
            add(i, f.tr(KINDS[i]), bytes, i);
        }
    } else {
        let mut remaining = s.bytes.saturating_sub(s.direct);
        for (i, (name, n)) in s.folders.iter().take(100).enumerate() {
            remaining = remaining.saturating_sub(*n);
            add(i, name, *n, s.folder_types.get(i).copied().unwrap_or(6));
        }
        add(100, f.tr("Files at root"), s.direct, 6);
        add(101, f.tr("Other folders"), remaining, 6);
    }
    items
}

fn panel(disk: &Rc<Disk>, f: &Fonts) -> View {
    let b = &disk.files;
    let d = b.data.borrow();
    let grouped = disk.group.get() != 0 && d.report.scan.is_some();
    let mut items: Vec<_> = if grouped {
        groups(disk, &d, f)
    } else {
        d.visible
            .iter()
            .filter_map(|&i| {
                let r = &d.report.rows[i];
                let bytes = *d.report.file_sizes.get(i)?;
                (bytes > 0).then(|| File {
                    bytes,
                    index: i,
                    kind: kind(&r[2]),
                    name: r[0].clone(),
                    detail: format!("{} · {}", r[3], r[1]),
                    selected: d.selected == Some(i),
                })
            })
            .collect()
    };
    items.sort_by_key(|v| std::cmp::Reverse(v.bytes));
    items.truncate(if grouped { 102 } else { 100 });
    let pre_scan = d.report.scan.is_none() && d.report.rows.is_empty() && !disk.state().replaying();
    let count = if grouped {
        if items.len() == 1 {
            f.tr("1 group").into()
        } else {
            format!("{} {}", items.len(), f.tr("groups"))
        }
    } else if pre_scan {
        format!(
            "{} {}",
            disk.volumes.data.borrow().report.rows.len(),
            f.tr("mounted")
        )
    } else {
        format!(
            "{} {} {} {}",
            d.visible.len(),
            f.tr("of"),
            d.report.rows.len(),
            f.tr("shown")
        )
    };
    let selection = if grouped {
        items.iter().find(|v| v.selected).map(|v| v.detail.clone())
    } else {
        d.selected
            .and_then(|i| d.report.rows.get(i))
            .map(|r| format!("{}   ·   {}", r[1], r[3]))
    };
    let path = selection
        .or_else(|| {
            d.scope
                .and_then(|key| key.title(&d.report, f))
                .map(|name| format!("{}   ·   {}", name, f.tr("Largest files")))
        })
        .or_else(|| {
            d.report
                .scan
                .as_ref()
                .map(|s| format!("{} {}   ·   {}", s.files, f.tr("files"), s.root))
        })
        .unwrap_or_else(|| {
            if pre_scan {
                f.tr("Storage overview").into()
            } else {
                f.tr("Largest files").into()
            }
        });
    let mut heading = row().with_v_anchor(VAnchor::STRETCH);
    if d.scope.is_some() {
        let back = disk.clone();
        heading = heading.add(Box::new(
            Button::new(f.tr("All files"), f.ui.clone())
                .secondary()
                .with_v_anchor(VAnchor::CENTER)
                .with_name("disk-clear-scope")
                .on_click(move || back.inspect(None)),
        ));
    } else if grouped {
        if let Some(file) = items.iter().find(|v| v.selected) {
            let key = if disk.group.get() == 1 {
                Scope::Type(file.index)
            } else {
                Scope::Folder(file.index)
            };
            let show = disk.clone();
            heading = heading.add(Box::new(
                Button::new(f.tr("Show files"), f.ui.clone())
                    .secondary()
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("disk-inspect")
                    .on_click(move || show.inspect(Some(key))),
            ));
        }
    }
    let heading = heading
        .add_flex(
            Box::new(
                label(f, &path, 15.)
                    .with_strong(true)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(path)
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("disk-path"),
            ),
            1.,
        )
        .add(Box::new(
            label(f, count, 13.)
                .with_dim(true)
                .with_v_anchor(VAnchor::CENTER)
                .with_name("inventory-count"),
        ));
    let map: View = if pre_scan {
        capacity_list(disk, f)
    } else if items.is_empty() {
        let help = if !d.query.is_empty() {
            "No matching files"
        } else if d.scope.is_some() {
            "No tracked files in this group"
        } else if disk.state().replaying() {
            "No recorded files here"
        } else if disk.busy() {
            "Scanning…"
        } else if d.report.scan.is_some() {
            "No files with a measured size"
        } else {
            "Start a volume scan or choose a folder"
        };
        Box::new(
            label(f, f.tr(help), 16.)
                .with_color(Color::rgb(0.78, 0.82, 0.91))
                .with_h_anchor(HAnchor::CENTER),
        )
    } else {
        let click = b.clone();
        let groups = disk.clone();
        Box::new(
            FileMap::new(
                items,
                f,
                disk.treemap.clone(),
                disk.state().settings().motion,
                disk.geometry.clone(),
                disk.group.get(),
                move |i| {
                    if grouped {
                        groups.focus.set(Some((click.version.get(), i)));
                        groups.change();
                        return;
                    }
                    let mut data = click.data.borrow_mut();
                    data.selected = Some(i);
                    click.scroll.set(data.visible.iter().position(|v| *v == i));
                    click.change();
                },
            )
            .with_name("disk-map"),
        )
    };
    let canvas = Container::new()
        .with_background(Color::rgb(0.045, 0.061, 0.095))
        .with_corner_radius(9.)
        .with_padding(10.)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::STRETCH)
        .add(map);
    let message = disk.note.borrow().text(f.language);
    let text = if !message.is_empty() {
        message.clone()
    } else if pre_scan {
        disk.volumes.data.borrow().report.note.clone()
    } else if d.report.note.is_empty() {
        "Ready to scan".into()
    } else {
        d.report.note.clone()
    };
    let mut left = column()
        .with_gap(6.)
        .add(fixed(26., Box::new(heading)))
        .add_flex(Box::new(canvas), 1.);
    if disk.busy() {
        left = left.add(Box::new(
            Display::activity(disk.started.get(), disk.state().settings().motion)
                .with_name("disk-progress"),
        ));
    } else if let Some(summary) = d.report.scan.as_ref().filter(|_| message.is_empty()) {
        if !summary.limited && summary.skipped == 0 {
            left = left.add(Box::new(Display::meter(
                Channel::Disk,
                Reading::Value(100.),
                false,
            )));
        }
    }
    left = left.add(Box::new(
        label(f, f.tr(&text), 13.)
            .with_h_anchor(HAnchor::STRETCH)
            .with_dim(true)
            .with_ellipsis_if_clipped(true)
            .with_tooltip(text)
            .with_name("inventory-note"),
    ));
    let overview = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(Box::new(left), 1.6)
        .add_flex(sidebar(disk, f, &d), 1.);
    Box::new(overview)
}
