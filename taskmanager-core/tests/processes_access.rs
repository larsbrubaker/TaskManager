//! Processes and Users through a screen reader: what the list says of each
//! process, group and tree branch, and that they can be selected, opened and
//! sorted from there while readings change.
mod common;
use agg_gui::{clock, ui_thread, AccessAction, AccessRole, Key, Modifiers, Size};
use common::{reader::Reader, Harness};
use std::sync::Arc;
use taskmanager_core::{
    language::Language,
    platform::inventory::{Reply, Report, Request},
    process::{ProcessKind, ProcessRow, ProcessStatus},
    settings::Motion,
    ActionError, AppState, Page, Pid, PlatformServices, ProcessKey, ProcessTable, Reading,
    Snapshot,
};

/// Ann is logged in; there is no other login.
struct Logins;
impl PlatformServices for Logins {
    fn is_demo(&self) -> bool {
        false
    }
    fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn open_url(&self, _: &str) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn request_inventory(&self, _: Request, reply: Reply) {
        let mut report = Report::default();
        report
            .rows
            .push(["ann", "Active", "console", ""].map(Into::into));
        reply.send(Ok(report)).unwrap();
    }
}

/// Three processes: all measured, the child of that one with nothing measured,
/// and one of which the system can't tell the owner or the memory.
fn sample() -> Vec<ProcessRow> {
    let mut atlas = ProcessRow::new(ProcessKey::new(21, 1), "Atlas");
    atlas.kind = ProcessKind::Application;
    atlas.status = ProcessStatus::Running;
    atlas.user = Reading::Value("ann".into());
    atlas.cpu_pct = Reading::Value(50.);
    atlas.memory = Reading::Value(1 << 30);
    let mut beacon = ProcessRow::new(ProcessKey::new(22, 1), "Beacon");
    beacon.parent = Some(Pid(21));
    beacon.status = ProcessStatus::Unknown;
    beacon.user = Reading::Value("ann".into());
    beacon.cpu_pct = Reading::Unavailable;
    beacon.memory = Reading::Unavailable;
    let mut compass = ProcessRow::new(ProcessKey::new(23, 1), "Compass");
    compass.status = ProcessStatus::Sleeping;
    compass.user = Reading::Unsupported;
    compass.cpu_pct = Reading::Value(10.);
    compass.memory = Reading::Unsupported;
    vec![atlas, beacon, compass]
}

fn ingest(state: &AppState, generation: u64, rows: Vec<ProcessRow>) {
    let mut snapshot = Snapshot::new(clock::now());
    snapshot.generation = generation;
    snapshot.process_count = Reading::Value(rows.len() as _);
    snapshot.processes = Reading::Value(ProcessTable::new(rows));
    state.ingest(snapshot.into());
}

fn open(page: Page, language: Language, mode: usize) -> Reader {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.language = language;
    });
    state.set_services(Arc::new(Logins));
    state.set_page(page);
    ingest(&state, 1, sample());
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    if mode > 0 {
        h.click("process-view");
        for _ in 0..mode {
            h.app.on_key_down(Key::ArrowDown, Modifiers::default());
        }
        h.app.on_key_down(Key::Enter, Modifiers::default());
    }
    Reader::new(h)
}

fn processes(mode: usize) -> Reader {
    open(Page::Processes, Language::English, mode)
}

fn rows(r: &Reader) -> Vec<String> {
    r.names(AccessRole::Row)
}

fn selected(r: &Reader) -> Option<u32> {
    r.h.state.selected_process().map(|key| key.pid.0)
}

#[test]
fn a_process_reads_its_cells_and_names_the_readings_it_lacks() {
    let _time = clock::scoped_virtual(None);
    let r = processes(0);
    let tables = r.of_role(AccessRole::Table);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].node.name.as_deref(), Some("Processes"));
    assert_eq!(
        rows(&r),
        [
            "Name, PID, Status, User, CPU, Memory",
            "Atlas, PID 21, Running, ann, 50.0%, 1.0 GB",
            "Compass, PID 23, Sleeping, User: Unsupported, 10.0%, Memory: Unsupported",
            "Beacon, PID 22, Status: Unknown, ann, CPU: Unavailable, Memory: Unavailable",
        ]
    );
}

#[test]
fn the_list_reads_in_spanish() {
    let _time = clock::scoped_virtual(None);
    let r = open(Page::Processes, Language::Spanish, 1);
    assert_eq!(
        rows(&r),
        [
            "Nombre, PID, Estado, Usuario, CPU, Memoria",
            "Aplicaciones, 1 proceso, Expandido, 50.0%, 1.0 GB",
            "Atlas, PID 21, En ejecución, ann, 50.0%, 1.0 GB",
            "Procesos en segundo plano, 2 procesos, Expandido, Al menos 10.0%, Memoria: No disponible",
            "Compass, PID 23, En espera, Usuario: No compatible, 10.0%, Memoria: No compatible",
            "Beacon, PID 22, Estado: Desconocido, ann, CPU: No disponible, Memoria: No disponible",
        ]
    );
}

#[test]
fn a_group_says_whether_it_is_open_and_pressing_it_changes_that() {
    let _time = clock::scoped_virtual(None);
    let mut r = processes(1);
    assert_eq!(
        rows(&r)[1],
        "Applications, 1 process, Expanded, 50.0%, 1.0 GB"
    );
    let group = r.row("Applications").id;
    r.press(group);
    assert_eq!(
        rows(&r)[1],
        "Applications, 1 process, Collapsed, 50.0%, 1.0 GB"
    );
    assert!(!rows(&r).iter().any(|row| row.contains("Atlas")));
    assert_eq!(r.row("Applications").id, group);
    r.press(group);
    assert!(rows(&r).iter().any(|row| row.contains("Atlas")));
}

#[test]
fn a_group_of_an_owner_the_system_cannot_tell_says_so() {
    let _time = clock::scoped_virtual(None);
    let r = processes(2);
    assert!(
        rows(&r)
            .iter()
            .any(|row| row.starts_with("User: Unsupported, 1 process, Expanded")),
        "{:?}",
        rows(&r)
    );
}

#[test]
fn a_group_is_known_as_closed_whatever_it_is_called() {
    let _time = clock::scoped_virtual(None);
    let mut r = open(Page::Processes, Language::Spanish, 1);
    let group = r.row("Aplicaciones").id;
    r.press(group);
    assert!(rows(&r)[1].starts_with("Aplicaciones, 1 proceso, Contraído"));

    let mut r = processes(2);
    let group = r.row("User: Unsupported, 1 process").id;
    r.press(group);
    r.row("User: Unsupported, 1 process, Collapsed");

    let mut r = open(Page::Users, Language::English, 0);
    let group = r.row("User: Unsupported, Collapsed").id;
    r.press(group);
    r.row("User: Unsupported, Expanded");
}

/// Some systems have no owners to tell, on others this one could not be read.
#[test]
fn an_owner_that_could_not_be_read_is_not_read_as_a_name() {
    let _time = clock::scoped_virtual(None);
    let unread = || {
        let mut rows = sample();
        rows[2].user = Reading::Unavailable;
        rows
    };
    for (page, language, mode, text) in [
        (
            Page::Processes,
            Language::English,
            2,
            "User: Unavailable, 1 process, Expanded",
        ),
        (
            Page::Processes,
            Language::Spanish,
            2,
            "Usuario: No disponible, 1 proceso, Expandido",
        ),
        (
            Page::Users,
            Language::English,
            0,
            "User: Unavailable, Collapsed, No known login, 1 process",
        ),
        (
            Page::Users,
            Language::Spanish,
            0,
            "Usuario: No disponible, Contraído, Sin sesión conocida",
        ),
    ] {
        let mut r = open(page, language, mode);
        ingest(&r.h.state, 2, unread());
        r.frame();
        let said = rows(&r);
        assert!(
            said.iter().any(|row| row.starts_with(text)),
            "{text}: {said:?}"
        );
    }
}

#[test]
fn a_tree_row_says_its_level_and_a_branch_whether_it_is_open() {
    let _time = clock::scoped_virtual(None);
    let mut r = processes(3);
    assert!(rows(&r)[1].starts_with("Atlas, Level 1, Expanded, PID 21"));
    assert!(rows(&r)[2].starts_with("Beacon, Level 2, PID 22"));
    assert!(rows(&r)[3].starts_with("Compass, Level 1, PID 23"));

    let name = r.row("Atlas").children[0];
    r.press(name);
    assert!(rows(&r)[1].starts_with("Atlas, Level 1, Collapsed, PID 21"));
    assert!(rows(&r)[2].starts_with("Compass"));
}

#[test]
fn users_reads_its_own_columns() {
    let _time = clock::scoped_virtual(None);
    let mut r = open(Page::Users, Language::English, 0);
    assert_eq!(r.of_role(AccessRole::Table).len(), 1);
    assert_eq!(
        r.of_role(AccessRole::Table)[0].node.name.as_deref(),
        Some("Users")
    );
    assert_eq!(rows(&r)[0], "User, Status, Processes, CPU, Memory, PID");
    assert_eq!(
        r.row("ann").node.name.as_deref(),
        Some("ann, Collapsed, Active, 2 processes, At least 50.0%, At least 1.0 GB")
    );
    let owner = r.row("ann").id;
    r.press(owner);
    assert_eq!(
        r.row("Atlas").node.name.as_deref(),
        Some("Atlas, Running, 50.0%, 1.0 GB, PID 21")
    );
}

#[test]
fn a_process_stays_the_same_row_while_readings_and_the_order_change() {
    let _time = clock::scoped_virtual(None);
    let mut r = processes(0);
    let atlas = r.row("Atlas").id;
    let place = |r: &Reader| r.row("Atlas").node.position.map(|p| p.index);
    assert_eq!(place(&r), Some(0));

    let mut next = sample();
    next[0].cpu_pct = Reading::Value(1.);
    ingest(&r.h.state, 2, next);
    r.frame();
    assert_eq!((place(&r), r.row("Atlas").id), (Some(1), atlas));

    r.press_header("Name");
    assert_eq!((place(&r), r.row("Atlas").id), (Some(0), atlas));

    // The number of a process that ended can be given to another one.
    let mut reused = sample();
    reused[0].key = ProcessKey::new(21, 2);
    ingest(&r.h.state, 3, reused);
    r.frame();
    assert_ne!(r.row("Atlas").id, atlas);
}

#[test]
fn moving_to_a_row_or_pressing_it_selects_its_process() {
    let _time = clock::scoped_virtual(None);
    let mut r = processes(0);
    let compass = r.row("Compass").id;
    assert!(r.ask(compass, &AccessAction::Focus));
    assert_eq!(selected(&r), Some(23));
    assert_eq!(r.row("Compass").node.selected, Some(true));
    let beacon = r.row("Beacon").id;
    r.press(beacon);
    assert_eq!(selected(&r), Some(22));
    assert_eq!(r.row("Compass").node.selected, Some(false));
}

#[test]
fn the_header_says_which_column_is_sorted_and_how() {
    let _time = clock::scoped_virtual(None);
    for page in [Page::Processes, Page::Users] {
        let mut r = open(page, Language::English, 0);
        let sorted = |r: &Reader| {
            let mut names = r.names(AccessRole::ColumnHeader);
            names.retain(|name| name.contains("Sorted"));
            names
        };
        assert_eq!(sorted(&r), ["CPU, Sorted descending"]);
        r.press_header("CPU, Sorted descending");
        assert_eq!(sorted(&r), ["CPU, Sorted ascending"]);
        r.press_header("Memory");
        assert_eq!(sorted(&r), ["Memory, Sorted descending"]);
        r.press_header("Status");
        assert_eq!(sorted(&r), ["Status, Sorted ascending"]);
    }
}

/// A cell is read with the name of its column, which need not say each time
/// how that is sorted.
#[test]
fn cells_do_not_repeat_how_their_column_is_sorted() {
    let _time = clock::scoped_virtual(None);
    let r = processes(0);
    let cells = r.of_role(AccessRole::Cell);
    let columns: Vec<_> = cells[..6]
        .iter()
        .map(|n| n.node.description.as_deref().unwrap_or("-"))
        .collect();
    assert_eq!(columns, ["Name", "PID", "Status", "User", "CPU", "Memory"]);
}
