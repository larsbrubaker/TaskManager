//! Installed Apps through a screen reader: what the list says of each app, and
//! that apps can be marked, selected and sorted from there. Goes through the
//! same `AccessTree` as the native shell.
mod common;
use agg_gui::{
    clock, ui_thread, AccessAction, AccessNodeId, AccessRole, AccessSnapshotNode, AccessTree, Size,
};
use common::Harness;
use std::sync::Arc;
use taskmanager_core::{
    language::Language,
    platform::inventory::{
        apps::{Application, PackageSource},
        Reply, Report, Request,
    },
    ActionError, AppState, Page, PlatformServices, ProcessKey,
};

/// Three apps: a plain one, one of unknown size and one from a package. Then
/// as many registrations of one more that are alike in every way, as Windows
/// can have in its 32-bit and 64-bit registry.
struct Apps(usize);
impl PlatformServices for Apps {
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
        for (name, size, package) in [
            ("Atlas", Some(1 << 20), None),
            ("Beacon", None, None),
            (
                "Compass",
                Some(1 << 30),
                Some("app/org.example.Compass/beta"),
            ),
        ] {
            report.rows.push([
                name.into(),
                "1.0".into(),
                "System".into(),
                format!("/apps/{name}"),
            ]);
            report.apps.push(Application {
                identifier: name.into(),
                size,
                package: package.map(Into::into),
                package_source: match package {
                    Some(_) => PackageSource::FlatpakUser,
                    None => PackageSource::default(),
                },
                ..Default::default()
            });
        }
        for _ in 0..self.0 {
            report
                .rows
                .push(["Twin", "2.0", "Shared", ""].map(Into::into));
            report.apps.push(Application {
                identifier: "Twin".into(),
                ..Default::default()
            });
        }
        reply.send(Ok(report)).unwrap();
    }
}

struct Reader {
    h: Harness,
    tree: AccessTree,
}

impl Reader {
    fn new(language: Language) -> Self {
        Self::with_twins(language, 0)
    }

    fn with_twins(language: Language, twins: usize) -> Self {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let state = AppState::new();
        state.edit_settings(|s| s.language = language);
        state.set_services(Arc::new(Apps(twins)));
        state.set_page(Page::InstalledApps);
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        let mut reader = Self {
            h,
            tree: AccessTree::new(),
        };
        reader.frame();
        reader
    }

    fn frame(&mut self) {
        self.h.frame();
        self.tree.update(&self.h.app, "TaskManager");
    }

    fn of_role(&self, role: AccessRole) -> Vec<AccessSnapshotNode> {
        let mut nodes = self.tree.full().expect("updated").nodes;
        nodes.retain(|n| n.node.role == role);
        nodes
    }

    /// The names of the parts of this kind, from the top.
    fn names(&self, role: AccessRole) -> Vec<String> {
        let mut nodes = self.of_role(role);
        nodes.sort_by(|a, b| {
            (a.bounds.y, a.bounds.x)
                .partial_cmp(&(b.bounds.y, b.bounds.x))
                .unwrap()
        });
        nodes.into_iter().filter_map(|n| n.node.name).collect()
    }

    /// The row of the app called `name`.
    fn row(&self, name: &str) -> AccessSnapshotNode {
        let mut rows = self.of_role(AccessRole::Row);
        rows.retain(|n| n.node.name.as_deref().is_some_and(|n| n.contains(name)));
        assert_eq!(rows.len(), 1, "rows of {name}");
        rows.remove(0)
    }

    fn press(&mut self, id: AccessNodeId) {
        assert!(self.tree.perform(&mut self.h.app, id, &AccessAction::Click));
        self.frame();
    }

    fn press_header(&mut self, name: &str) {
        let mut headers = self.of_role(AccessRole::ColumnHeader);
        headers.retain(|n| n.node.name.as_deref() == Some(name));
        self.press(headers[0].id);
    }
}

#[test]
fn the_list_reads_marks_names_packages_and_sizes() {
    let _time = clock::scoped_virtual(None);
    let reader = Reader::new(Language::English);
    let tables = reader.of_role(AccessRole::Table);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].node.name.as_deref(), Some("Installed Apps"));
    assert_eq!(
        reader.names(AccessRole::ColumnHeader),
        ["Size mark", "Name", "Size"]
    );
    assert_eq!(
        reader.names(AccessRole::Row),
        [
            "Size mark, Name, Size",
            "Not marked, Atlas, 1.0 MB",
            "Not marked, Beacon, Size unavailable",
            "Not marked, Compass, Flatpak · Current user · beta, 1.0 GB",
        ]
    );
}

#[test]
fn the_list_reads_in_spanish() {
    let _time = clock::scoped_virtual(None);
    let reader = Reader::new(Language::Spanish);
    let rows = reader.names(AccessRole::Row);
    assert_eq!(rows[0], "Marca de tamaño, Nombre, Tamaño");
    assert_eq!(rows[2], "Sin marcar, Beacon, Tamaño no disponible");
}

#[test]
fn pressing_a_mark_marks_and_pressing_a_row_selects() {
    let _time = clock::scoped_virtual(None);
    let mut reader = Reader::new(Language::English);
    let mark = reader.row("Compass").children[0];
    reader.press(mark);
    assert_eq!(
        reader.row("Compass").node.name.as_deref(),
        Some("Marked, Compass, Flatpak · Current user · beta, 1.0 GB")
    );
    assert_eq!(reader.h.label_text("app-name"), "Atlas");

    let row = reader.row("Compass").id;
    reader.press(row);
    assert_eq!(reader.h.label_text("app-name"), "Compass");

    reader.press_header("Size mark");
    let rows = reader.names(AccessRole::Row);
    assert!(
        rows[1..].iter().all(|r| r.starts_with("Not marked")),
        "{rows:?}"
    );
}

#[test]
fn an_app_stays_the_same_row_when_sorted_filtered_and_read_again() {
    let _time = clock::scoped_virtual(None);
    let mut reader = Reader::new(Language::English);
    let row = reader.row("Compass").id;
    let place = |r: &Reader| r.row("Compass").node.position.map(|p| p.index);
    assert_eq!(place(&reader), Some(2));

    reader.press_header("Name");
    assert_eq!((place(&reader), reader.row("Compass").id), (Some(0), row));

    reader.h.click("inventory-search");
    reader.h.app.on_text_input("Compass");
    reader.frame();
    assert_eq!(reader.names(AccessRole::Row).len(), 2);
    assert_eq!(reader.row("Compass").id, row);

    reader.h.click("inventory-refresh");
    reader.frame();
    assert_eq!(reader.row("Compass").id, row);
}

#[test]
fn two_registrations_that_read_alike_are_told_apart() {
    let _time = clock::scoped_virtual(None);
    let mut reader = Reader::with_twins(Language::English, 2);
    let twins = |r: &Reader| {
        let mut rows = r.of_role(AccessRole::Row);
        rows.retain(|n| n.node.name.as_deref().is_some_and(|n| n.contains("Twin")));
        rows.sort_by_key(|n| n.node.position.map(|p| p.index));
        rows
    };
    let before = twins(&reader);
    assert_eq!(before.len(), 2);
    assert_ne!(before[0].id, before[1].id);

    reader.press(before[1].children[0]);
    let marked: Vec<_> = twins(&reader)
        .into_iter()
        .map(|n| n.node.name.is_some_and(|n| n.starts_with("Marked")))
        .collect();
    assert_eq!(marked, [false, true]);

    reader.h.click("inventory-search");
    reader.h.app.on_text_input("Twin");
    reader.frame();
    let ids = |rows: Vec<AccessSnapshotNode>| rows.into_iter().map(|n| n.id).collect::<Vec<_>>();
    assert_eq!(ids(twins(&reader)), ids(before));
}
