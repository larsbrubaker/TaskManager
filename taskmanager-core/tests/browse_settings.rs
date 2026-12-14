//! A temporary visit to Settings must not change what the user was filtering.
mod common;
use agg_gui::{clock, ui_thread, Key, Modifiers, TextField};
use common::Harness;
use taskmanager_core::{settings::Motion, AppState, Page, ThemeChoice};

fn open(page: Page) -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = Motion::Off);
    state.set_page(page);
    Harness::with_state(state)
}
fn text(h: &Harness, id: &str) -> String {
    agg_gui::widget::find_widget_by_id(h.app.root(), id)
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<TextField>()
        .unwrap()
        .text()
}
fn visit(h: &mut Harness) {
    let page = h.state.page();
    h.click("settings-button");
    assert_eq!(h.state.page(), Page::Settings);
    h.state.set_theme(ThemeChoice::Dark);
    h.frame();
    h.app.on_key_down(Key::Escape, Modifiers::default());
    h.frame();
    assert_eq!(h.state.page(), page);
}
fn next(h: &mut Harness, id: &str) {
    h.click(id);
    h.app.on_key_down(Key::ArrowDown, Modifiers::default());
    h.app.on_key_down(Key::Enter, Modifiers::default());
    h.frame();
}

#[test]
fn preserve_the_exact_query_and_apply_it_to_the_new_rows() {
    let _clock = clock::scoped_virtual(None);
    for page in [
        Page::Processes,
        Page::Users,
        Page::Services,
        Page::StartupApps,
        Page::Drivers,
        Page::Connections,
        Page::InstalledApps,
        Page::DiskSpace,
    ] {
        let mut h = open(page);
        let (search, count) = if matches!(page, Page::Processes | Page::Users) {
            ("process-search", "process-count")
        } else {
            ("inventory-search", "inventory-count")
        };
        let original = h.label_text(count);
        let query = "  No matches Δ  ";
        h.click(search);
        h.app.on_text_input(query);
        h.frame();
        let filtered = h.label_text(count);
        assert_ne!(original, filtered, "{page:?}");
        visit(&mut h);
        assert_eq!(text(&h, search), query, "{page:?}");
        assert_eq!(h.label_text(count), filtered, "{page:?}");
        h.state.set_page(Page::Summary);
        h.frame();
        h.state.set_page(page);
        h.frame();
        assert_eq!(text(&h, search), "", "{page:?}");
        assert_eq!(h.label_text(count), original, "{page:?}");
    }
}

#[test]
fn preserve_process_grouping_across_display_changes_and_settings() {
    let _clock = clock::scoped_virtual(None);
    let mut h = open(Page::Processes);
    next(&mut h, "process-view");
    h.click("process-search");
    h.app.on_text_input(" Web Browser ");
    h.frame();
    let count = h.label_text("process-count");
    h.state.edit_settings(|s| s.per_core = !s.per_core);
    h.frame();
    assert_eq!(text(&h, "process-search"), " Web Browser ");
    visit(&mut h);
    assert_eq!(h.property("process-view", "selected"), "1");
    assert_eq!(h.label_text("process-count"), count);
}

#[test]
fn service_category_and_disk_group_keep_their_meaning() {
    let _clock = clock::scoped_virtual(None);
    let mut h = open(Page::Services);
    h.click("inventory-filter-1");
    visit(&mut h);
    assert_eq!(h.property("inventory-filter", "selected"), "1");
    assert_eq!(h.label_text("inventory-count"), "2 of 4 shown");
    h.state.set_page(Page::DiskSpace);
    h.frame();
    next(&mut h, "disk-group");
    next(&mut h, "disk-view");
    h.click("disk-expand");
    h.click("inventory-search");
    h.app.on_text_input("Archives");
    h.frame();
    visit(&mut h);
    assert_eq!(h.property("disk-group", "selected"), "1");
    assert_eq!(h.property("disk-view", "selected"), "1");
    assert_eq!(h.label_text("inventory-count"), "1 group");
    assert_eq!(h.property("disk-expand", "label"), "Hide files");
    h.click("file-tile-3");
    h.click("disk-inspect");
    assert_eq!(text(&h, "inventory-search"), "");
    assert_eq!(h.label_text("inventory-count"), "11 of 100 shown");
}

#[test]
fn disk_returns_to_the_chosen_scan_and_scope_without_reopening_the_drawer() {
    let _clock = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    h.click("Scan Downloads");
    h.click("disk-history-1");
    h.click("disk-type-0");
    h.click("disk-expand");
    let height = h.rect("disk-map").height;
    assert_eq!(h.label_text("inventory-count"), "34 of 100 shown");
    h.state.edit_settings(|s| s.motion = Motion::Fps60);
    visit(&mut h);
    assert_eq!(h.label_text("inventory-count"), "34 of 100 shown");
    assert_eq!(h.rect("disk-map").height, height);
    h.click("Scan Downloads");
    assert_eq!(h.label_text("inventory-count"), "4 of 4 shown");
    assert!(!h.visible("disk-clear-scope"));
}

fn click(h: &mut Harness, x: f64, y: f64) {
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
}

#[test]
fn settings_restores_process_order_and_scroll_but_never_confirmation() {
    let _clock = clock::scoped_virtual(None);
    let mut h = open(Page::Processes);
    let table = h.rect("process-table");
    let x = table.x + 75.;
    let y = h.size.height - table.y - table.height;
    click(&mut h, x, y + 16.);
    h.app.on_mouse_move(x, y + 49.);
    h.app.on_mouse_wheel(x, y + 49., -14.);
    clock::advance(std::time::Duration::from_millis(500));
    h.frame();
    visit(&mut h);
    click(&mut h, x, y + 49.);
    let selected = h.state.selected_process().unwrap();
    let mut reference = open(Page::Processes);
    click(&mut reference, x, y + 16.);
    reference.app.on_mouse_move(x, y + 49.);
    reference.app.on_mouse_wheel(x, y + 49., -14.);
    clock::advance(std::time::Duration::from_millis(500));
    reference.frame();
    click(&mut reference, x, y + 49.);
    assert_eq!(Some(selected), reference.state.selected_process());
    h.click("process-force");
    assert!(h.visible("process-confirm"));
    visit(&mut h);
    assert!(!h.visible("process-confirm"));
    assert_eq!(h.state.selected_process(), Some(selected));
}

#[test]
fn grouping_scoped_files_keeps_the_typed_filter() {
    let _clock = clock::scoped_virtual(None);
    let mut h = open(Page::DiskSpace);
    h.frame();
    h.click("disk-folder-1");
    h.click("inventory-search");
    h.app.on_text_input("Archives");
    h.frame();
    next(&mut h, "disk-group");
    assert_eq!(text(&h, "inventory-search"), "Archives");
    assert_eq!(h.label_text("inventory-count"), "1 group");
    visit(&mut h);
    assert_eq!(h.label_text("inventory-count"), "1 group");
}

#[test]
fn search_uses_the_space_beside_the_count_without_jumping_while_typing() {
    use agg_gui::{Label, Size, Widget};
    use taskmanager_core::language::Language;
    let _clock = clock::scoped_virtual(None);
    for page in [Page::Processes, Page::Users] {
        let mut h = open(page);
        h.state.edit_settings(|s| s.language = Language::Spanish);
        h.size = Size::new(800., 600.);
        h.frame();
        let field = h.rect("process-search");
        let caption = agg_gui::widget::find_widget_by_id(h.app.root(), "process-search")
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<TextField>()
            .unwrap()
            .placeholder_text();
        assert!(caption.contains("usuario"));
        let fonts = taskmanager_core::install_theme_and_fonts(1.).unwrap();
        let needed = Label::new(caption, fonts.ui.clone())
            .with_font_size(14.)
            .layout(Size::new(800., 40.))
            .width
            + 14.;
        assert!(field.width >= needed, "{page:?} {field:?} needs {needed}");
        h.click("process-search");
        h.mark("process-search");
        for term in ["Web", " Browser", " xyz"] {
            h.app.on_text_input(term);
            h.frame();
            assert_eq!(h.rect("process-search"), field);
            let count = h.rect("process-count");
            assert!((count.y + count.height / 2. - field.y - field.height / 2.).abs() <= 1.);
            assert_eq!(h.property("process-count", "ellipsis_active"), "false");
            assert!(count.x >= field.x + field.width && count.x + count.width <= h.size.width);
        }
        h.size.width += 300.;
        h.frame();
        assert!(h.is_marked("process-search"));
        assert_eq!(h.rect("process-search").width, field.width + 300.);
        assert_eq!(text(&h, "process-search"), "Web Browser xyz");
    }
}
