//! Drive the process list with the keyboard alone, through the shell's key
//! dispatch. Samples are fixed, so each test knows the order of the rows.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, MouseButton, Rect, Size};
use common::Harness;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use taskmanager_core::{
    language::Language, process::ProcessRow, settings::Motion, ActionError, AppState, Page, Pid,
    PlatformServices, ProcessKey, ProcessTable, Reading, Snapshot,
};

const ROW: f64 = 26.;

/// Records requests to end a process instead of acting on them.
#[derive(Default)]
struct Service(Mutex<Vec<ProcessKey>>);

impl PlatformServices for Service {
    fn is_demo(&self) -> bool {
        false
    }
    fn end_process(&self, key: ProcessKey, _: bool) -> Result<(), ActionError> {
        self.0.lock().unwrap().push(key);
        Ok(())
    }
    fn open_url(&self, _: &str) -> Result<(), ActionError> {
        unreachable!()
    }
}

/// Pid, parent (0 for none), owner and CPU.
type Row = (u32, u32, &'static str, f32);

const FLAT: [Row; 4] = [
    (11, 0, "ann", 50.),
    (12, 0, "ann", 40.),
    (13, 0, "bob", 30.),
    (14, 0, "bob", 20.),
];
/// 21 has the children 22 (itself the parent of 23) and 24; 25 stands alone.
const TREE: [Row; 5] = [
    (21, 0, "ann", 50.),
    (22, 21, "ann", 40.),
    (23, 22, "ann", 30.),
    (24, 21, "ann", 20.),
    (25, 0, "ann", 10.),
];
const MANY: usize = 60;

fn many() -> Vec<Row> {
    (0..MANY as u32)
        .map(|i| (100 + i, 0, "ann", 90. - i as f32))
        .collect()
}

fn ingest(state: &AppState, generation: u64, rows: &[Row]) {
    let mut snapshot = Snapshot::new(clock::now());
    snapshot.generation = generation;
    snapshot.process_count = Reading::Value(rows.len() as _);
    let rows = rows.iter().map(|&(pid, parent, user, cpu)| {
        let mut row = ProcessRow::new(ProcessKey::new(pid, 1), format!("Worker {pid}"));
        row.parent = (parent > 0).then_some(Pid(parent));
        row.user = Reading::Value(user.into());
        row.cpu_pct = Reading::Value(cpu);
        row
    });
    snapshot.processes = Reading::Value(ProcessTable::new(rows.collect()));
    state.ingest(snapshot.into());
}

fn open(page: Page, rows: &[Row]) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    state.set_page(page);
    ingest(&state, 1, rows);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

/// The Processes page in view `mode` of its combo box, with the list focused.
fn open_view(mode: usize, rows: &[Row]) -> Harness {
    let mut h = open(Page::Processes, rows);
    h.click("process-view");
    for _ in 0..mode {
        press(&mut h, Key::ArrowDown);
    }
    press(&mut h, Key::Enter);
    assert_eq!(h.property("process-view", "selected"), mode.to_string());
    focus_list(&mut h);
    h
}

fn press(h: &mut Harness, key: Key) {
    h.app.on_key_down(key, Modifiers::default());
    h.frame();
}

/// Reach the list as a keyboard user does: Tab on from the search field.
fn focus_list(h: &mut Harness) {
    h.click("process-search");
    press(h, Key::Tab);
}

fn list_focused(h: &Harness) -> bool {
    h.app.focused_widget_type_name() == Some("TableBody")
}

fn selected(h: &Harness) -> Option<u32> {
    h.state.selected_process().map(|key| key.pid.0)
}

fn click_at(h: &mut Harness, x: f64, y: f64, button: MouseButton) {
    h.app.on_mouse_move(x, y);
    h.app.on_mouse_down(x, y, button, Modifiers::default());
    h.app.on_mouse_up(x, y, button, Modifiers::default());
    h.frame();
}

/// Click row `row` of those in view, in the second column, away from the
/// tree's disclosure arrows.
fn click_row(h: &mut Harness, row: usize, button: MouseButton) {
    let table = h.rect("process-table");
    let top = h.size.height - (table.y + table.height);
    let x = table.x + table.width - 563.;
    click_at(h, x, top + 49. + row as f64 * ROW, button);
}

/// Click the last row in view.
fn click_bottom(h: &mut Harness) {
    let table = h.rect("process-table");
    let x = table.x + table.width - 563.;
    let y = h.size.height - table.y - 3. - ROW / 2.;
    click_at(h, x, y, MouseButton::Left);
}

fn rows_shown(h: &Harness) -> String {
    h.label_text("process-count")
}

fn menu_target(h: &Harness, name: &str) -> Option<Rect> {
    let host = agg_gui::widget::find_widget_by_id(h.app.root(), "process-actions")?;
    let mut targets = Vec::new();
    host.find_named_targets(name, &mut targets);
    let mut target = targets.first()?.rect_local;
    let origin = h.rect("process-actions");
    target.x += origin.x;
    target.y += origin.y;
    Some(target)
}

#[test]
fn arrows_select_rows_and_the_details_follow() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(0, &FLAT);
    assert_eq!(selected(&h), None);
    for (key, pid) in [
        (Key::ArrowDown, 11),
        (Key::ArrowDown, 12),
        (Key::ArrowDown, 13),
        (Key::ArrowUp, 12),
        (Key::End, 14),
        (Key::ArrowDown, 14),
        (Key::Home, 11),
        (Key::PageDown, 14),
        (Key::PageUp, 11),
    ] {
        press(&mut h, key.clone());
        assert_eq!(selected(&h), Some(pid), "{key:?}");
        assert!(h.label_text("process-title").contains(&pid.to_string()));
    }
}

#[test]
fn a_live_resort_keeps_the_process_and_steps_from_its_new_place() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(0, &FLAT);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(12));
    clock::advance(Duration::from_secs(1));
    let mut rows = FLAT;
    rows[1].3 = 25.;
    ingest(&h.state, 2, &rows);
    h.frame();
    assert_eq!(selected(&h), Some(12));
    // 12 now stands between 13 and 14.
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(14));
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::ArrowUp);
    assert_eq!(selected(&h), Some(13));
}

#[test]
fn end_and_home_scroll_to_the_row_they_select() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(0, &many());
    press(&mut h, Key::End);
    let last = 100 + MANY as u32 - 1;
    assert_eq!(selected(&h), Some(last));
    // A click on the bottom row in view meets the row End selected.
    click_bottom(&mut h);
    assert_eq!(selected(&h), Some(last));
    press(&mut h, Key::PageUp);
    let up = selected(&h).unwrap();
    assert!(up < last - 1 && up > 100, "{up}");
    press(&mut h, Key::Home);
    assert_eq!(selected(&h), Some(100));
    click_row(&mut h, 1, MouseButton::Left);
    assert_eq!(selected(&h), Some(101));
    click_row(&mut h, 0, MouseButton::Left);
    assert_eq!(selected(&h), Some(100));
}

#[test]
fn collapsed_owners_open_and_lead_to_their_processes() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Users, &FLAT);
    focus_list(&mut h);
    // ann (90 %) then bob (50 %), both collapsed.
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(13));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(selected(&h), None);
    // Collapsing keeps bob current: up from it is ann, whose Right opens it.
    press(&mut h, Key::ArrowLeft);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(11));
}

#[test]
fn groups_step_toggle_and_do_nothing_when_already_there() {
    let _time = clock::scoped_virtual(None);
    // By user: ann, 11, 12, bob, 13, 14.
    let mut h = open_view(2, &FLAT);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowLeft);
    assert!(rows_shown(&h).starts_with("2 of 4"));
    press(&mut h, Key::ArrowLeft);
    assert!(rows_shown(&h).starts_with("2 of 4"));
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(13));
    // Right on a process has nothing to open.
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(13));
    press(&mut h, Key::Home);
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowRight);
    assert_eq!(rows_shown(&h), "4 rows");
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(11));
}

#[test]
fn keys_between_two_frames_see_the_rows_the_last_one_opened() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Users, &FLAT);
    focus_list(&mut h);
    for key in [Key::ArrowDown, Key::ArrowRight, Key::ArrowRight] {
        h.app.on_key_down(key, Modifiers::default());
    }
    h.frame();
    assert_eq!(selected(&h), Some(11));
    press(&mut h, Key::Home);
    press(&mut h, Key::ArrowLeft);
    h.app.on_key_down(Key::Enter, Modifiers::default());
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(11));
    // The last group has no row below it until it opens.
    let mut h = open(Page::Users, &FLAT);
    focus_list(&mut h);
    press(&mut h, Key::End);
    h.app.on_key_down(Key::ArrowRight, Modifiers::default());
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(13));
    // Closing ann shortens the list, whose last row End must still find.
    press(&mut h, Key::ArrowLeft);
    press(&mut h, Key::ArrowLeft);
    press(&mut h, Key::Home);
    press(&mut h, Key::ArrowRight);
    h.app.on_key_down(Key::ArrowLeft, Modifiers::default());
    press(&mut h, Key::End);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(13));
}

#[test]
fn a_group_stops_being_current_when_it_vanishes_or_a_process_is_selected() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(2, &FLAT);
    press(&mut h, Key::End);
    for _ in 0..2 {
        press(&mut h, Key::ArrowUp);
    }
    assert_eq!(selected(&h), None);
    // bob is current; he leaves, and comes back.
    ingest(&h.state, 2, &FLAT[..2]);
    h.frame();
    ingest(&h.state, 3, &FLAT);
    h.frame();
    press(&mut h, Key::ArrowLeft);
    assert_eq!(rows_shown(&h), "4 rows");
    // Entered anew from the top: ann. A process selected elsewhere takes over.
    press(&mut h, Key::ArrowDown);
    h.state.show_process(ProcessKey::new(13, 1));
    h.frame();
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(14));
    // A click does too, and so does a search.
    press(&mut h, Key::Home);
    click_row(&mut h, 1, MouseButton::Left);
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(12));
    press(&mut h, Key::Home);
    h.click("process-search");
    h.app.on_text_input("worker");
    h.frame();
    press(&mut h, Key::Tab);
    press(&mut h, Key::ArrowLeft);
    assert_eq!(rows_shown(&h), "4 rows");
}

#[test]
fn clicking_a_group_toggles_it_and_makes_it_current() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(2, &FLAT);
    click_row(&mut h, 1, MouseButton::Left);
    assert_eq!(selected(&h), Some(11));
    click_row(&mut h, 3, MouseButton::Left);
    assert!(list_focused(&h));
    assert!(rows_shown(&h).starts_with("2 of 4"));
    assert_eq!(selected(&h), None);
    press(&mut h, Key::ArrowRight);
    assert_eq!(rows_shown(&h), "4 rows");
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(13));
}

#[test]
fn delete_after_a_group_click_never_reaches_the_process_selected_before() {
    let _time = clock::scoped_virtual(None);
    // By user: ann, 11, 12, bob, 13, 14.
    let mut h = open_view(2, &FLAT);
    h.state.set_services(Arc::new(Service::default()));
    click_row(&mut h, 1, MouseButton::Left);
    assert_eq!(selected(&h), Some(11));
    click_row(&mut h, 0, MouseButton::Left);
    press(&mut h, Key::Delete);
    assert!(!h.visible("process-confirm"));
    // With ann closed, bob is the second row. His processes then exit.
    click_row(&mut h, 1, MouseButton::Left);
    ingest(&h.state, 2, &FLAT[..2]);
    h.frame();
    assert!(list_focused(&h));
    press(&mut h, Key::Delete);
    assert!(!h.visible("process-confirm"));

    let mut h = open_view(2, &FLAT);
    h.state.set_services(Arc::new(Service::default()));
    click_row(&mut h, 1, MouseButton::Left);
    click_row(&mut h, 0, MouseButton::Left);
    h.click("process-view");
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::Enter);
    assert_eq!(h.property("process-view", "selected"), "0");
    focus_list(&mut h);
    press(&mut h, Key::Delete);
    assert!(!h.visible("process-confirm"));
}

#[test]
fn a_current_group_outlives_a_rebuild_but_not_the_page_visit() {
    let _time = clock::scoped_virtual(None);
    // Right opens the current group, and does nothing without one.
    let right_opens = |h: &mut Harness| {
        focus_list(h);
        press(h, Key::ArrowRight);
        press(h, Key::ArrowRight);
        selected(h)
    };
    let current_bob = || {
        let mut h = open(Page::Users, &FLAT);
        focus_list(&mut h);
        press(&mut h, Key::End);
        h
    };
    let mut h = current_bob();
    h.state.edit_settings(|s| s.language = Language::Spanish);
    h.frame();
    assert_eq!(right_opens(&mut h), Some(13));

    let mut h = current_bob();
    h.state.set_page(Page::Settings);
    h.frame();
    h.state.set_page(Page::Users);
    h.frame();
    assert_eq!(right_opens(&mut h), Some(13));

    let mut h = current_bob();
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.set_page(Page::Users);
    h.frame();
    assert_eq!(right_opens(&mut h), None);

    let mut h = current_bob();
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    ingest(&h.state, 2, &FLAT);
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    h.frame();
    assert_eq!(right_opens(&mut h), None);
}

#[test]
fn left_and_right_walk_the_tree() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(3, &TREE);
    press(&mut h, Key::ArrowDown);
    for (key, pid) in [
        (Key::ArrowRight, 22),
        (Key::ArrowRight, 23),
        (Key::ArrowRight, 23),
        (Key::ArrowLeft, 22),
    ] {
        press(&mut h, key);
        assert_eq!(selected(&h), Some(pid));
        assert_eq!(rows_shown(&h), "5 rows");
    }
    press(&mut h, Key::ArrowLeft);
    assert_eq!(selected(&h), Some(22));
    assert!(rows_shown(&h).starts_with("4 of 5"));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(selected(&h), Some(21));
    press(&mut h, Key::ArrowLeft);
    assert!(rows_shown(&h).starts_with("2 of 5"));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(selected(&h), Some(21));
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(21));
    assert!(rows_shown(&h).starts_with("4 of 5"));
    // Search results are flat: 23 has no parent to go to.
    h.click("process-search");
    h.app.on_text_input("23");
    h.frame();
    press(&mut h, Key::Tab);
    press(&mut h, Key::ArrowDown);
    for key in [Key::ArrowLeft, Key::ArrowRight] {
        press(&mut h, key);
        assert_eq!(selected(&h), Some(23));
    }
}

#[test]
fn right_does_not_enter_a_branch_whose_only_child_is_hidden() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(3, &TREE);
    h.state.enable_desktop(Some(Pid(23)));
    h.state.edit_settings(|s| s.show_self = false);
    h.frame();
    focus_list(&mut h);
    press(&mut h, Key::Home);
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(22));
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(22));
}

#[test]
fn modified_arrows_leave_branches_alone() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(3, &TREE);
    press(&mut h, Key::ArrowDown);
    for mods in [
        Modifiers {
            shift: true,
            ..Default::default()
        },
        Modifiers {
            ctrl: true,
            ..Default::default()
        },
        Modifiers {
            alt: true,
            ..Default::default()
        },
        Modifiers {
            meta: true,
            ..Default::default()
        },
    ] {
        for key in [Key::ArrowLeft, Key::ArrowRight] {
            h.app.on_key_down(key, mods);
            h.frame();
            assert_eq!(selected(&h), Some(21));
            assert_eq!(rows_shown(&h), "5 rows");
        }
    }
}

#[test]
fn left_and_right_scroll_to_the_row_they_reach() {
    let _time = clock::scoped_virtual(None);
    // One parent, with every other row its child.
    let mut rows = many();
    for row in &mut rows[1..] {
        row.1 = 100;
    }
    let mut h = open_view(3, &rows);
    press(&mut h, Key::End);
    press(&mut h, Key::ArrowLeft);
    assert_eq!(selected(&h), Some(100));
    click_row(&mut h, 0, MouseButton::Left);
    assert_eq!(selected(&h), Some(100));
    // With a childless row above it for each row in view but one, the parent
    // is the bottom row and its first child is just out of sight.
    let table = h.rect("process-table");
    let above = ((table.height - 6. - 33.) / ROW).floor() as u32 - 1;
    let mut rows: Vec<Row> = (0..above).map(|i| (500 + i, 0, "ann", 99.)).collect();
    rows.push((600, 0, "ann", 50.));
    rows.extend((1..30).map(|i| (600 + i, 600, "ann", 40. - i as f32)));
    let mut h = open_view(3, &rows);
    for _ in 0..=above {
        press(&mut h, Key::ArrowDown);
    }
    assert_eq!(selected(&h), Some(600));
    press(&mut h, Key::ArrowRight);
    assert_eq!(selected(&h), Some(601));
    click_bottom(&mut h);
    assert_eq!(selected(&h), Some(601));
}

#[test]
fn arrow_keys_animate_the_disclosure_like_a_click() {
    fn arrow(h: &mut Harness, ms: u64) -> Vec<u8> {
        clock::advance(Duration::from_millis(ms));
        h.frame();
        let r = h.rect("process-table");
        let x = r.x as usize + 8;
        let y = (h.size.height - r.y - r.height) as usize + 42;
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        (y..y + 14)
            .flat_map(|row| {
                let start = (row * 1100 + x) * 4;
                pixels[start..start + 56].iter().copied()
            })
            .collect()
    }
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Users, &FLAT);
    h.state.edit_settings(|s| s.motion = Motion::Fps60);
    focus_list(&mut h);
    press(&mut h, Key::ArrowDown);
    let closed = arrow(&mut h, 300);
    press(&mut h, Key::ArrowRight);
    let midway = arrow(&mut h, 66);
    let opened = arrow(&mut h, 300);
    assert!(closed != midway && midway != opened && closed != opened);
    press(&mut h, Key::ArrowLeft);
    assert!(arrow(&mut h, 300) == closed);
}

#[test]
fn enter_toggles_a_group_and_opens_a_process() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(2, &FLAT);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert!(rows_shown(&h).starts_with("2 of 4"));
    press(&mut h, Key::Enter);
    assert_eq!(rows_shown(&h), "4 rows");
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.property("process-properties", "label"), "Properties");
    // Properties opens and stays open, as from the popup.
    for _ in 0..2 {
        press(&mut h, Key::Enter);
        assert_eq!(h.property("process-properties", "label"), "Fewer details");
    }
}

#[test]
fn delete_asks_and_only_the_button_confirms() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(0, &FLAT);
    let service = Arc::new(Service::default());
    h.state.set_services(service.clone());
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Delete);
    assert!(list_focused(&h));
    assert!(h.visible("process-confirm"));
    press(&mut h, Key::Enter);
    assert!(h.visible("process-confirm"));
    assert!(service.0.lock().unwrap().is_empty());
    press(&mut h, Key::Escape);
    assert!(!h.visible("process-confirm"));
    assert_eq!(h.property("process-properties", "label"), "Properties");
    press(&mut h, Key::Delete);
    assert!(h.visible("process-confirm"));
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(12));
    assert!(!h.visible("process-confirm"));
    press(&mut h, Key::ArrowUp);
    assert!(!h.visible("process-confirm"));
    assert!(service.0.lock().unwrap().is_empty());
}

#[test]
fn tab_stops_at_the_list_once() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Processes, &FLAT);
    h.click("process-search");
    press(&mut h, Key::Tab);
    assert!(list_focused(&h));
    press(&mut h, Key::Tab);
    let next = h.app.focused_widget_type_name();
    assert!(
        !matches!(next, Some("TableBody" | "ProcessActions")),
        "{next:?}"
    );
    h.app.on_key_down(
        Key::Tab,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert!(list_focused(&h));
}

#[test]
fn clicks_rankings_and_the_popup_leave_the_list_focused() {
    let _time = clock::scoped_virtual(None);
    let mut h = open(Page::Processes, &FLAT);
    h.click("rank-cpu-1");
    assert!(list_focused(&h));
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(13));
    h.click("process-search");
    click_row(&mut h, 0, MouseButton::Left);
    assert!(list_focused(&h));
    // The popup takes the arrows while it is open.
    click_row(&mut h, 1, MouseButton::Right);
    assert!(menu_target(&h, "menu-properties").is_some());
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(12));
    press(&mut h, Key::Enter);
    assert!(menu_target(&h, "menu-properties").is_none());
    assert_eq!(h.property("process-properties", "label"), "Fewer details");
    assert!(list_focused(&h));
    click_row(&mut h, 1, MouseButton::Right);
    press(&mut h, Key::Escape);
    assert!(menu_target(&h, "menu-properties").is_none());
    assert!(list_focused(&h));
    // So does a click on one of its items.
    click_row(&mut h, 1, MouseButton::Right);
    let item = menu_target(&h, "menu-properties").unwrap();
    let y = h.size.height - item.y - item.height / 2.;
    click_at(&mut h, item.x + item.width / 2., y, MouseButton::Left);
    assert!(menu_target(&h, "menu-properties").is_none());
    assert!(list_focused(&h));
    press(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), Some(13));
}

#[test]
fn keys_in_the_search_field_do_not_move_the_list() {
    let _time = clock::scoped_virtual(None);
    let mut h = open_view(2, &FLAT);
    h.click("process-search");
    h.app.on_text_input("worker");
    h.frame();
    for key in [
        Key::ArrowDown,
        Key::ArrowUp,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::PageDown,
        Key::PageUp,
        Key::Home,
        Key::End,
        Key::Enter,
        Key::Delete,
    ] {
        press(&mut h, key.clone());
        assert_eq!(selected(&h), None, "{key:?}");
        assert_eq!(rows_shown(&h), "4 rows", "{key:?}");
        assert!(!list_focused(&h));
    }
}

#[path = "process_keyboard/view.rs"]
mod view;
