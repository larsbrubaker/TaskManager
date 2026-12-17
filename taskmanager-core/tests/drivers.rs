//! Driver inventory, selection and detail rendering.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use taskmanager_core::{AppState, Page, ThemeChoice};

fn drivers() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.start_demo();
    s.set_theme(ThemeChoice::Dark);
    s.set_page(Page::Drivers);
    let mut h = Harness::with_state(s);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

#[test]
fn segments_filter_the_list_but_totals_describe_the_snapshot() {
    let _time = clock::scoped_virtual(None);
    let mut h = drivers();
    assert_eq!(h.label_text("inventory-count"), "6 of 6 shown");
    assert_eq!(h.label_text("drivers-loaded"), "4");
    assert_eq!(h.label_text("drivers-third"), "2");
    for (i, n) in [(2, 2), (3, 2), (4, 4), (1, 4), (0, 6)] {
        h.click(&format!("drivers-filter-{i}"));
        assert_eq!(h.label_text("inventory-count"), format!("{n} of 6 shown"));
        assert_eq!(h.label_text("drivers-loaded"), "4");
    }
    h.click("drivers-filter-2");
    h.click("inventory-refresh");
    assert_eq!(h.label_text("inventory-count"), "2 of 6 shown");
}

#[test]
fn copy_uses_selected_metadata_and_never_opens_a_demo_path() {
    let _time = clock::scoped_virtual(None);
    let _clip = agg_gui::clipboard::simulate();
    let mut h = drivers();
    assert!(!h.visible("driver-reveal"));
    h.click("inventory-search");
    h.app.on_text_input("Sonora");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "1 of 6 shown");
    assert_eq!(h.label_text("driver-title"), "Audio Controller");
    h.click("driver-copy");
    let copied = agg_gui::clipboard::get_text().unwrap();
    assert!(copied.contains("demo.audio") && copied.contains("Sonora") && copied.contains("2.1"));
    h.click("drivers-filter-2");
    assert!(!h.visible("driver-copy"));
    assert_eq!(h.label_text("inventory-count"), "0 of 6 shown");
}

#[test]
fn selection_updates_memory_and_copy_target_immediately() {
    let _time = clock::scoped_virtual(None);
    let _clip = agg_gui::clipboard::simulate();
    let mut h = drivers();
    assert_eq!(h.label_text("driver-share"), "9.1%");
    let r = h.rect("drivers-filter-0");
    let (x, y) = (r.x + 80., 700. - r.y + 128.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
    assert_eq!(h.label_text("driver-share"), "72.7%");
    h.click("driver-copy");
    assert!(agg_gui::clipboard::get_text()
        .unwrap()
        .contains("demo.graphics"));
}

#[test]
fn live_reveal_is_bound_to_row_and_unavailable_in_replay() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::Sender,
        Arc,
    };
    use taskmanager_core::{
        platform::inventory::{DriverInfo, Reply, Report, Request},
        ActionError, PlatformServices, ProcessKey,
    };
    #[derive(Default)]
    struct Live(AtomicUsize);
    impl PlatformServices for Live {
        fn is_demo(&self) -> bool {
            false
        }
        fn supports_reveal(&self) -> bool {
            true
        }
        fn request_inventory(&self, _: Request, reply: Reply) {
            reply
                .send(Ok(Report {
                    rows: vec![["Example", "Loaded", "1", "org.example"].map(String::from); 10000],
                    drivers: vec![
                        DriverInfo {
                            path: Some("/fixture/Example.kext".into()),
                            ..Default::default()
                        };
                        10000
                    ],
                    ..Default::default()
                }))
                .unwrap();
        }
        fn reveal_driver(&self, id: String, path: String, reply: Sender<Result<(), ActionError>>) {
            assert_eq!(id, "org.example");
            assert_eq!(path, "/fixture/Example.kext");
            self.0.fetch_add(1, Ordering::Relaxed);
            reply.send(Err(ActionError::PermissionDenied)).unwrap();
        }
        fn end_process(&self, _: ProcessKey, _: bool) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
        fn open_url(&self, _: &str) -> Result<(), ActionError> {
            Err(ActionError::Unsupported)
        }
    }
    let _time = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let s = AppState::new();
    s.start_demo();
    let live = Arc::new(Live::default());
    s.set_services(live.clone());
    s.set_page(Page::Drivers);
    let mut h = Harness::with_state(s);
    h.size = Size::new(1100., 700.);
    h.frame();
    assert_eq!(h.label_text("drivers-loaded"), "10000");
    assert_eq!(h.property("drivers-loaded", "font_size"), "18.0");
    assert_eq!(h.label_text("drivers-wired"), "—");
    assert_eq!(h.label_text("drivers-third"), "—");
    h.click("driver-reveal");
    h.frame();
    assert_eq!(live.0.load(Ordering::Relaxed), 1);
    assert_eq!(h.label_text("driver-feedback"), "Could not reveal driver");
    h.click("status-record");
    h.click("inventory-refresh");
    clock::advance(std::time::Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert_eq!(h.label_text("driver-title"), "Example");
    h.state
        .edit_settings(|s| s.language = taskmanager_core::language::Language::Spanish);
    h.size = Size::new(800., 600.);
    h.frame();
    assert_eq!(h.property("inventory-count", "ellipsis_active"), "false");
    assert_eq!(h.label_text("inventory-count"), "10000 / 10000");
    assert!(!h.visible("driver-reveal"));
    assert!(!h.visible("inventory-refresh"));
    assert!(h.visible("driver-copy"));
}

#[test]
fn selection_glides_as_one_row_and_respects_motion_off() {
    use taskmanager_core::settings::Motion;
    let _time = clock::scoped_virtual(None);
    for mode in [Motion::Fps60, Motion::Off] {
        let mut h = drivers();
        h.state.edit_settings(|s| s.motion = mode);
        h.frame();
        let r = h.rect("drivers-filter-0");
        let (x, y) = (r.x + 80., 700. - r.y + 128.);
        let center = |h: &mut Harness| {
            let mut fb = agg_gui::Framebuffer::new(1100, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            let ys: Vec<_> = (280..380)
                .filter(|&y| {
                    let start = (1100 * y + 437) * 4;
                    pixels[start + 2] > 175 && pixels[start] < 110
                })
                .collect();
            assert!(
                (43..=47).contains(&ys.len()),
                "highlight height {}",
                ys.len()
            );
            ys.iter().sum::<usize>() / ys.len()
        };
        let start = center(&mut h);
        h.app.on_mouse_move(x, y);
        h.app
            .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
        h.app
            .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
        h.frame();
        clock::advance(std::time::Duration::from_millis(50));
        h.frame();
        let mid = center(&mut h);
        clock::advance(std::time::Duration::from_millis(250));
        h.frame();
        let end = center(&mut h);
        assert_eq!(end - start, 49);
        if mode == Motion::Off {
            assert_eq!(mid, end)
        } else {
            assert!(start < mid && mid < end)
        }
    }
}

#[test]
fn loaded_module_facts_follow_search_selection_and_copy() {
    let _time = clock::scoped_virtual(None);
    let _clip = agg_gui::clipboard::simulate();
    let mut h = drivers();
    assert_eq!(h.label_text("driver-index"), "7");
    assert_eq!(h.label_text("driver-refs"), "0");
    assert_eq!(h.label_text("driver-dependencies"), "1");
    assert!(h.visible("driver-size"));
    h.click("driver-copy");
    let text = agg_gui::clipboard::get_text().unwrap();
    assert!(text.contains("Linked modules: 1"));
    assert!(text.contains("demo.usb"));
    h.click("inventory-search");
    h.app.on_text_input("demo.usb");
    h.frame();
    assert_eq!(h.label_text("inventory-count"), "2 of 6 shown");
    h.click("drivers-filter-2");
    assert!(!h.visible("driver-index"));
}

#[test]
fn driver_panels_stay_dark_in_light_mode_and_translate_module_facts() {
    let _time = clock::scoped_virtual(None);
    let mut h = drivers();
    h.state.set_theme(ThemeChoice::Light);
    h.state
        .edit_settings(|prefs| prefs.language = taskmanager_core::language::Language::Spanish);
    h.frame();
    let mut fb = agg_gui::Framebuffer::new(1100, 700);
    h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
    let pixels = fb.pixels_flipped();
    for (x, y) in [(330, 133), (640, 605), (924, 250)] {
        let start = (y * 1100 + x) * 4;
        assert!(
            pixels[start..start + 3].iter().all(|v| *v < 110),
            "dark panel at {x},{y}"
        );
    }
    assert_eq!(h.label_text("driver-refs-caption"), "Referencias");
    assert!(h.visible("driver-note"));
    assert!(h.rect("driver-share").y > h.rect("driver-copy").y + h.rect("driver-copy").height);
    for id in ["driver-size-caption", "driver-dependencies-caption"] {
        let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap();
        assert_eq!(label.shown_text(), label.text_str());
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_DRIVER_PREVIEW") {
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&pixels, 1100, 700).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn follow_a_link_using_the_sorted_visible_rows_and_clear_it_on_filter_change() {
    let _time = clock::scoped_virtual(None);
    let mut h = drivers();
    h.click("driver-linked-toggle");
    clock::advance(std::time::Duration::from_millis(240));
    h.frame();
    assert!(h.visible("driver-link-3"));
    h.click("driver-link-3");
    assert_eq!(h.label_text("driver-title"), "USB Storage");
    assert_eq!(h.label_text("driver-index"), "3");
    assert!(!h.visible("driver-link-3"));
    h.click("drivers-filter-3");
    assert_eq!(h.label_text("driver-title"), "Audio Controller");
    h.click("driver-linked-toggle");
    clock::advance(std::time::Duration::from_millis(240));
    h.frame();
    assert!(!h.visible("driver-link-3"));
    assert!(h.visible("driver-link-hidden-3"));
    h.click("drivers-filter-0");
    assert!(!h.visible("driver-link-3"));
}

#[test]
fn linked_rows_expand_and_reverse_from_the_last_frame() {
    use std::time::Duration;
    let _time = clock::scoped_virtual(None);
    let mut h = drivers();
    let start = h.rect("driver-share").y;
    h.click("driver-linked-toggle");
    clock::advance(Duration::from_millis(50));
    h.frame();
    let mid = h.rect("driver-share").y;
    h.click("driver-linked-toggle");
    assert_eq!(mid, h.rect("driver-share").y);
    clock::advance(Duration::from_millis(300));
    h.frame();
    assert_eq!(start, h.rect("driver-share").y);
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    h.click("driver-linked-toggle");
    let end = h.rect("driver-share").y;
    assert!(end < mid && mid < start);
    assert!(h.visible("driver-link-3"));
}

#[test]
fn compact_driver_breakdown_keeps_all_labels_and_counts_visible() {
    use taskmanager_core::language::Language;
    let _time = clock::scoped_virtual(None);
    let mut h = drivers();
    h.size = Size::new(800., 600.);
    for lang in [Language::English, Language::Spanish] {
        h.state.edit_settings(|s| s.language = lang);
        h.frame();
        h.frame();
        for id in (0..4).map(|n| format!("inventory-caption-{n}")).chain(
            [
                "inventory-count",
                "drivers-loaded",
                "drivers-third",
                "drivers-wired",
                "driver-time",
            ]
            .map(String::from),
        ) {
            assert_eq!(h.property(&id, "ellipsis_active"), "false", "{lang:?} {id}");
        }
        assert!(h.rect("driver-time").x + h.rect("driver-time").width <= 787.);
        assert!(h.visible("driver-icon"));
    }
}

#[test]
fn driver_summary_aligns_the_share_rings_with_the_readings() {
    let _time = clock::scoped_virtual(None);
    let mut h = drivers();
    h.state.set_theme(ThemeChoice::Light);
    for width in [1242., 800., 1100.] {
        h.size = Size::new(width, 700.);
        h.frame();
        let y = h.rect("inventory-share-1").y;
        for slot in [0, 1, 2] {
            assert_eq!(h.rect(&format!("inventory-share-{slot}")).y, y);
        }
        for id in [
            "inventory-count",
            "drivers-loaded",
            "drivers-third",
            "drivers-wired",
        ] {
            assert_eq!(h.property(id, "ellipsis_active"), "false", "{width} {id}");
            if width >= 1100. {
                assert!(
                    h.property(id, "font_size").parse::<f64>().unwrap() >= 17.,
                    "{id}"
                );
            }
        }
        if let Some(dir) = std::env::var_os("TASKMANAGER_DRIVER_LAYOUT") {
            let mut fb = agg_gui::Framebuffer::new(width as u32, 700);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("drivers-{width}.png")),
                agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), width as u32, 700)
                    .unwrap(),
            )
            .unwrap();
        }
    }
}
