//! Drive search, drilldown, and confirmed actions using only simulated processes.

mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{AppState, Page};

fn demo() -> Harness {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_demo();
    clock::advance(Duration::from_secs(1));
    state.tick_demo();
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h
}

#[test]
fn summary_selection_survives_updates_and_filter_stays_editable() {
    let _time = clock::scoped_virtual(None);
    let mut h = demo();
    let key = h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .top_by_cpu(1)[0]
        .key;
    h.click("top-process-0");
    assert_eq!(h.state.page(), Page::Processes);
    assert_eq!(h.state.selected_process(), Some(key));
    let table = h.rect("process-table");
    assert!(table.height > 300. && table.y > 150., "{table:?}");
    assert!(h.label_text("process-title").contains(&key.pid.to_string()));
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert_eq!(h.state.selected_process(), Some(key));
    h.click("process-search");
    h.app.on_text_input("no matching name xyz");
    h.frame();
    assert!(h.label_text("process-count").starts_with("0 of "));
    assert!(h.label_text("process-empty").contains("No processes"));
    assert!(h.state.selected_process().is_none());
}

#[test]
fn ending_a_demo_process_requires_confirmation_and_retains_the_exit() {
    let _time = clock::scoped_virtual(None);
    let mut h = demo();
    let key = h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .iter()
        .find(|p| p.user.value().is_some_and(|u| u != "root") && p.key.pid.0 > 1 && !p.is_exited())
        .unwrap()
        .key;
    h.state.show_process(key);
    h.frame();
    h.click("process-force");
    assert!(h.label_text("process-path").contains("Unsaved"));
    h.click("process-cancel");
    assert!(!h.visible("process-confirm"));
    h.click("process-end");
    h.click("process-confirm");
    assert_eq!(h.label_text("process-path"), "Termination requested.");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    assert!(h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .get(&key)
        .unwrap()
        .is_exited());
    assert!(!h.visible("process-end"));
}

#[derive(Default)]
struct WindowService {
    actions: std::sync::Mutex<Vec<(taskmanager_core::ProcessKey, bool)>>,
    icons: std::sync::Mutex<Option<taskmanager_core::platform::inventory::apps::ProcessIcons>>,
}

impl taskmanager_core::PlatformServices for WindowService {
    fn process_icons(&self) -> Option<taskmanager_core::platform::inventory::apps::ProcessIcons> {
        self.icons.lock().unwrap().take()
    }
    fn is_demo(&self) -> bool {
        false
    }
    fn supports_reveal(&self) -> bool {
        true
    }
    fn reveal_executable(
        &self,
        _key: taskmanager_core::ProcessKey,
        path: String,
        reply: std::sync::mpsc::Sender<Result<(), taskmanager_core::ActionError>>,
    ) {
        assert!(!path.is_empty());
        reply
            .send(Err(taskmanager_core::ActionError::IdentityChanged))
            .expect("response");
    }
    fn closes_window(&self) -> bool {
        true
    }
    fn end_process(
        &self,
        key: taskmanager_core::ProcessKey,
        force: bool,
    ) -> Result<(), taskmanager_core::ActionError> {
        self.actions.lock().expect("action log").push((key, force));
        if force {
            Ok(())
        } else {
            Err(taskmanager_core::ActionError::Unsupported)
        }
    }
    fn open_url(&self, _: &str) -> Result<(), taskmanager_core::ActionError> {
        unreachable!()
    }
}

#[test]
fn window_close_is_confirmed_and_never_retries_as_force() {
    use taskmanager_core::process::ProcessKind;
    let _time = clock::scoped_virtual(None);
    let mut h = demo();
    let service = std::sync::Arc::new(WindowService::default());
    h.state.set_services(service.clone());
    let find = |kind| {
        h.state
            .telemetry()
            .unwrap()
            .latest()
            .unwrap()
            .processes
            .value()
            .unwrap()
            .iter()
            .find(|p| p.kind == kind && p.key.pid.0 > 1 && !p.is_exited())
            .unwrap()
            .key
    };
    let background = find(ProcessKind::Background);
    let app = find(ProcessKind::Application);
    h.state.show_process(background);
    h.frame();
    assert!(!h.visible("process-end"));
    assert!(h.visible("process-force"));
    h.state.show_process(app);
    h.frame();
    h.click("process-end");
    assert!(h.label_text("process-path").contains("Close window"));
    assert!(!h.visible("process-reveal"));
    h.click("process-cancel");
    assert!(service.actions.lock().unwrap().is_empty());
    h.click("process-reveal");
    h.frame();
    assert!(h.label_text("process-path").contains("changed identity"));
    h.click("process-end");
    h.click("process-confirm");
    assert_eq!(
        h.label_text("process-path"),
        "No application window is available to close."
    );
    assert_eq!(&*service.actions.lock().unwrap(), &[(app, false)]);
    h.click("process-force");
    h.click("process-confirm");
    assert_eq!(
        &*service.actions.lock().unwrap(),
        &[(app, false), (app, true)]
    );
}

#[test]
fn process_copy_uses_the_path_even_after_showing_feedback() {
    let _time = clock::scoped_virtual(None);
    let _clipboard = agg_gui::clipboard::simulate();
    let mut h = demo();
    let (key, path) = h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .iter()
        .find_map(|p| Some((p.key, p.exe.clone()?)))
        .unwrap();
    h.state.show_process(key);
    h.frame();
    h.click("process-copy");
    assert_eq!(agg_gui::clipboard::get_text().as_ref(), Some(&path));
    assert!(!h.visible("process-reveal"));
    agg_gui::clipboard::set_text("");
    h.click("process-copy");
    assert_eq!(agg_gui::clipboard::get_text().as_ref(), Some(&path));
}

#[test]
fn showing_another_process_on_the_same_page_refreshes_the_action_target() {
    let _time = clock::scoped_virtual(None);
    let mut h = demo();
    let keys: Vec<_> = h
        .state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .iter()
        .filter(|p| p.key.pid.0 > 1 && !p.is_exited())
        .take(2)
        .map(|p| p.key)
        .collect();
    h.state.show_process(keys[0]);
    h.frame();
    h.click("process-end");
    h.state.show_process(keys[1]);
    h.frame();
    assert!(!h.visible("process-confirm"));
    assert!(h
        .label_text("process-title")
        .ends_with(&format!("({})", keys[1].pid)));
    h.state.show_process(keys[0]);
    h.frame();
    assert!(!h.visible("process-confirm"));
}

#[test]
fn properties_expand_smoothly_retarget_and_honor_reduced_motion() {
    let _time = clock::scoped_virtual(None);
    let mut h = demo();
    h.click("top-process-0");
    let height = h.rect("process-table").height;
    h.click("process-properties");
    clock::advance(Duration::from_millis(60));
    h.frame();
    let partial = h.rect("process-table").height;
    assert!(partial < height && partial > height - 144.);
    h.click("process-properties");
    assert!((partial - h.rect("process-table").height).abs() < 1.);
    clock::advance(Duration::from_millis(250));
    h.frame();
    assert_eq!(h.rect("process-table").height, height);
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    h.frame();
    h.click("process-properties");
    assert_eq!(h.rect("process-table").height, height - 144.);
    assert_eq!(h.label_text("property-arch"), "arm64");
    assert!(h.label_text("property-start").ends_with("UTC"));
    assert!(h.rect("property-start").y > 0.);
    h.click("process-properties");
    assert_eq!(h.rect("process-table").height, height);
}

#[test]
fn properties_show_sampled_uptime_next_to_memory_and_io() {
    let _time = clock::scoped_virtual(None);
    let mut h = demo();
    h.click("top-process-0");
    h.click("process-properties");
    clock::advance(Duration::from_millis(250));
    h.frame();
    let age = h.label_text("property-uptime");
    assert!(
        age.ends_with(" h") || age.ends_with(" min") || age.ends_with(" s"),
        "{age}"
    );
    assert_eq!(h.rect("property-uptime").y, h.rect("property-private").y);
    assert_eq!(h.rect("property-uptime").x, h.rect("property-start").x);
}

#[test]
fn large_process_counters_keep_exact_values_in_both_display_fonts() {
    use taskmanager_core::{
        process::ProcessRow,
        settings::{DisplayFont, Motion},
        ProcessKey, ProcessTable, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let key = ProcessKey::new(2077, 589);
    for font in [DisplayFont::NotoSans, DisplayFont::CascadiaCode] {
        let state = AppState::new();
        state.start_native(Default::default());
        state.edit_settings(|s| {
            s.display_font = font;
            s.motion = Motion::Off;
        });
        let mut p = ProcessRow::new(key, "Worker");
        p.priority = Reading::Value(-10);
        p.page_faults = Reading::Value(4_294_967_295);
        p.private_memory = Reading::Value(123456789);
        p.disk_total_read = Reading::Value(0);
        p.started_unix_ms = Reading::Value(1_750_000_000_000);
        let mut sample = Snapshot::new(clock::now());
        sample.generation = 1;
        sample.processes = Reading::Value(ProcessTable::new(vec![p]));
        state.ingest(sample.into());
        state.show_process(key);
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        h.frame();
        h.click("process-properties");
        assert_eq!(h.label_text("property-priority"), "-10");
        assert_eq!(h.label_text("property-faults"), "4 294 967 295");
        assert_eq!(
            h.tooltip("property-private").as_deref(),
            Some("123 456 789 B")
        );
        assert_eq!(h.tooltip("property-read").as_deref(), Some("0 B"));
        assert_eq!(
            h.tooltip("property-written").as_deref(),
            Some("Unavailable")
        );
        for id in ["property-start", "property-faults", "property-private"] {
            assert_eq!(h.property(id, "ellipsis_active"), "false", "{font:?} {id}");
        }
    }
}

fn press_row(h: &mut Harness, row: usize, button: agg_gui::MouseButton) {
    let table = h.rect("process-table");
    let x = table.x + 80.;
    let y = h.size.height - (table.y + table.height) + 49. + row as f64 * 26.;
    h.app.on_mouse_move(x, y);
    h.app.on_mouse_down(x, y, button, Default::default());
    h.app.on_mouse_up(x, y, button, Default::default());
    h.frame();
}

fn menu_target(h: &Harness, name: &str) -> Option<agg_gui::Rect> {
    let host = agg_gui::widget::find_widget_by_id(h.app.root(), "process-actions")?;
    let mut targets = Vec::new();
    host.find_named_targets(name, &mut targets);
    let mut target = targets.first()?.rect_local;
    let origin = h.rect("process-actions");
    target.x += origin.x;
    target.y += origin.y;
    Some(target)
}

fn choose(h: &mut Harness, name: &str) {
    let r = menu_target(h, name).unwrap_or_else(|| panic!("missing {name}"));
    let (x, y) = (r.x + r.width / 2., h.size.height - r.y - r.height / 2.);
    h.app.on_mouse_move(x, y);
    h.app
        .on_mouse_down(x, y, agg_gui::MouseButton::Left, Default::default());
    h.app
        .on_mouse_up(x, y, agg_gui::MouseButton::Left, Default::default());
    h.frame();
}

#[test]
fn process_menu_tracks_identity_across_resorts_and_confirms_only_after_selection() {
    let _clock = clock::scoped_virtual(None);
    let _clipboard = agg_gui::clipboard::simulate();
    let mut h = demo();
    h.state.set_page(Page::Processes);
    h.frame();
    press_row(&mut h, 0, agg_gui::MouseButton::Right);
    assert!(menu_target(&h, "menu-end").is_some());
    let key = h.state.selected_process().unwrap();
    let title = h.label_text("process-title");
    assert!(!h.visible("process-confirm"));
    for _ in 0..8 {
        clock::advance(Duration::from_secs(1));
        h.state.tick_demo();
        h.frame();
    }
    assert_eq!(h.state.selected_process(), Some(key));
    assert_ne!(
        h.state
            .telemetry()
            .unwrap()
            .latest()
            .unwrap()
            .processes
            .value()
            .unwrap()
            .top_by_cpu(1)[0]
            .key,
        key
    );
    if let Some(path) = std::env::var_os("TASKMANAGER_PROCESS_MENU_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 1100, 700).unwrap(),
        )
        .unwrap();
    }
    choose(&mut h, "menu-end");
    assert_eq!(h.label_text("process-title"), title);
    assert!(h.visible("process-confirm"));
    h.click("process-cancel");
    press_row(&mut h, 1, agg_gui::MouseButton::Right);
    let path = h.label_text("process-path");
    choose(&mut h, "menu-copy");
    assert_eq!(agg_gui::clipboard::get_text(), Some(path));
    press_row(&mut h, 1, agg_gui::MouseButton::Right);
    choose(&mut h, "menu-properties");
    clock::advance(Duration::from_millis(400));
    h.frame();
    assert_eq!(h.property("process-properties", "label"), "Fewer details");
}

#[test]
fn delete_only_requests_confirmation_when_the_table_has_focus() {
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.state.set_page(Page::Processes);
    h.frame();
    press_row(&mut h, 0, agg_gui::MouseButton::Left);
    assert!(h.visible("process-end"));
    h.app.on_key_down(agg_gui::Key::Delete, Default::default());
    h.frame();
    assert!(h.visible("process-confirm"));
    h.app.on_key_down(agg_gui::Key::Escape, Default::default());
    h.frame();
    assert!(!h.visible("process-confirm"));
    h.click("process-search");
    h.app.on_key_down(agg_gui::Key::Delete, Default::default());
    h.frame();
    assert!(!h.visible("process-confirm"));
}

#[test]
fn replay_menu_is_read_only_and_escape_dismisses_it() {
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    h.state.tick_demo();
    h.frame();
    h.click("status-stop");
    assert!(h.state.replaying());
    h.state.set_page(Page::Processes);
    h.frame();
    press_row(&mut h, 0, agg_gui::MouseButton::Right);
    assert!(menu_target(&h, "menu-properties").is_some());
    for id in ["menu-end", "menu-force", "menu-reveal"] {
        assert!(menu_target(&h, id).is_none());
    }
    h.app.on_key_down(agg_gui::Key::Escape, Default::default());
    h.frame();
    assert!(menu_target(&h, "menu-properties").is_none());
}

#[test]
fn user_group_arrow_eases_reverses_and_respects_motion_off() {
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
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.state.set_page(Page::Users);
    h.frame();
    clock::advance(Duration::from_secs(1));
    press_row(&mut h, 0, agg_gui::MouseButton::Left);
    let closed = arrow(&mut h, 0);
    let midway = arrow(&mut h, 66);
    assert!(closed != midway);
    press_row(&mut h, 0, agg_gui::MouseButton::Left);
    assert!(arrow(&mut h, 0) == midway);
    assert!(arrow(&mut h, 300) == closed);
    h.state
        .edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    press_row(&mut h, 0, agg_gui::MouseButton::Left);
    let open = arrow(&mut h, 0);
    assert!(open != closed && open != midway);
    assert!(arrow(&mut h, 300) == open);
}

#[test]
fn process_rankings_follow_the_filter_and_jump_to_the_measured_row() {
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.state.set_page(Page::Processes);
    h.frame();
    let (cpu, memory) = {
        let data = h.state.telemetry().unwrap();
        let table = data.latest().unwrap().processes.value().unwrap();
        let cpu = table.top_by_cpu(1)[0].key;
        let (_, std::cmp::Reverse(memory)) = table
            .iter()
            .filter(|p| !p.is_exited())
            .filter_map(|p| Some((*p.memory.value()?, std::cmp::Reverse(p.key))))
            .max()
            .unwrap();
        (cpu, memory)
    };
    assert!(h
        .tooltip("rank-cpu-0")
        .unwrap()
        .contains(&cpu.pid.to_string()));
    h.click("rank-memory-0");
    assert_eq!(h.state.selected_process(), Some(memory));
    assert!(!h.visible("rank-cpu-0"));
    h.click("process-search");
    h.app.on_text_input("Web Browser");
    h.frame();
    for id in ["rank-cpu-0", "rank-memory-0"] {
        assert!(h.tooltip(id).unwrap().contains("Web Browser"));
    }
    h.click("rank-cpu-0");
    assert!(h.label_text("process-title").contains("Web Browser"));
}

#[test]
fn native_artwork_only_requests_visible_apps_and_moves_with_the_executable() {
    verify_artwork(Page::Processes);
}

#[test]
fn summary_artwork_follows_the_executable_across_samples() {
    verify_artwork(Page::Summary);
}

fn verify_artwork(page: Page) {
    use std::sync::{
        mpsc::{channel, sync_channel},
        Arc,
    };
    use taskmanager_core::{
        platform::inventory::apps::{AppIcon, ProcessIcons},
        process::{ProcessKind, ProcessRow},
        ProcessKey, ProcessTable, Reading, Snapshot,
    };
    let _clock = clock::scoped_virtual(None);
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    let service = Arc::new(WindowService::default());
    let (requests, paths) = sync_channel(64);
    let (reply, results) = channel();
    *service.icons.lock().unwrap() = Some(ProcessIcons { requests, results });
    state.set_services(service);
    state.set_page(page);
    let sample = |generation| {
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        let rows = (1..=50)
            .map(|i| {
                let mut row = ProcessRow::new(ProcessKey::new(i + 10, 1), format!("App {i}"));
                row.kind = ProcessKind::Application;
                row.exe = Some(format!("/Applications/A{i}.app/Contents/MacOS/A{i}"));
                row.cpu_pct = Reading::Value(if generation == 2 && i == 2 {
                    11.
                } else {
                    10. / i as f32
                });
                row
            })
            .collect();
        snapshot.processes = Reading::Value(ProcessTable::new(rows));
        snapshot.into()
    };
    state.ingest(sample(1));
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    let requested = paths.try_iter().collect::<Vec<_>>();
    assert!(requested.contains(&"/Applications/A1.app".to_owned()));
    assert!(!requested.contains(&"/Applications/A50.app".to_owned()));
    let rgba = [255, 0, 145, 255];
    reply
        .send((
            "/Applications/A1.app".into(),
            AppIcon::new(rgba.repeat(AppIcon::LEN / 4)),
        ))
        .unwrap();
    let icon_row = |h: &mut Harness| {
        h.frame();
        let mut fb = agg_gui::Framebuffer::new(1100, 700);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        let pixels = fb.pixels_flipped();
        if page == Page::Summary {
            return (0..2).find(|i| {
                let r = h.rect(&format!("top-process-{i}"));
                let y = (h.size.height - r.y - r.height * 0.5) as usize;
                let start = (y * 1100 + r.x as usize) * 4;
                pixels[start..start + r.width as usize * 4]
                    .as_chunks::<4>()
                    .0
                    .contains(&rgba)
            });
        }
        let r = h.rect("process-table");
        let y = (h.size.height - r.y - r.height) as usize + 49;
        (0..2).find(|i| {
            let start = ((y + i * 26) * 1100 + r.x as usize + 20) * 4;
            pixels[start..start + 4] == rgba
        })
    };
    assert_eq!(icon_row(&mut h), Some(0));
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    h.state.ingest(sample(2));
    assert_eq!(icon_row(&mut h), Some(1));
    assert!(!paths.try_iter().any(|path| path == "/Applications/A1.app"));
    h.click("status-stop");
    assert!(h.state.replaying());
    h.state.set_page(page);
    assert_eq!(icon_row(&mut h), None);
    assert!(paths.try_recv().is_err());
}

#[test]
fn fault_ranking_opens_the_measured_process_and_reverses_without_losing_focus() {
    let _clock = clock::scoped_virtual(None);
    let mut h = demo();
    h.state.set_page(Page::Processes);
    h.frame();
    let settle = |h: &mut Harness| {
        clock::advance(Duration::from_millis(300));
        h.frame();
    };
    h.click("rank-switch");
    clock::advance(Duration::from_millis(20));
    h.frame();
    h.click("rank-switch");
    settle(&mut h);
    assert!(h.visible("rank-memory-0"));
    h.click("rank-switch");
    settle(&mut h);
    assert!(h.visible("rank-faults-0"));
    assert!(h.visible("rank-cpu-0"));
    assert_eq!(h.rect("rank-cpu-0").y, h.rect("rank-faults-0").y);
    assert_eq!(h.rect("rank-cpu-0").height, h.rect("rank-faults-0").height);
    h.click("process-search");
    h.app.on_text_input("Web Browser");
    h.frame();
    assert!(h.tooltip("rank-faults-0").unwrap().contains("Web Browser"));
    h.click("rank-faults-0");
    h.click("process-properties");
    settle(&mut h);
    assert!(h.label_text("property-fault-rate").parse::<f64>().unwrap() > 0.);
}

#[test]
fn context_switch_ranking_shares_the_selected_process_rate_and_filter() {
    let _time = clock::scoped_virtual(None);
    for motion in [
        taskmanager_core::settings::Motion::Fps60,
        taskmanager_core::settings::Motion::Off,
    ] {
        let mut h = demo();
        h.state.edit_settings(|p| p.motion = motion);
        h.state.set_page(Page::Processes);
        h.frame();
        h.click("rank-context-toggle");
        if motion.fps() > 0 {
            clock::advance(Duration::from_millis(50));
            h.frame();
            assert!(h.visible("rank-cpu-0"));
            clock::advance(Duration::from_millis(180));
            h.frame();
        }
        assert!(h.visible("rank-switches-0"));
        assert!(h.visible("rank-memory-0"));
        h.click("process-search");
        h.app.on_text_input("Web Browser");
        h.frame();
        assert!(h
            .tooltip("rank-switches-0")
            .unwrap()
            .contains("Web Browser"));
        let rate = h.label_text("rank-switches-value-0");
        assert!(rate.parse::<f64>().unwrap() > 0.);
        let pid = h.label_text("rank-switches-pid-0");
        h.click("rank-switches-0");
        assert_eq!(
            pid,
            format!("PID {}", h.state.selected_process().unwrap().pid)
        );
        h.click("process-properties");
        clock::advance(Duration::from_millis(300));
        h.frame();
        assert_eq!(h.label_text("property-switch-rate"), rate);
    }
}

#[test]
fn switch_rates_preserve_idle_gaps_and_identity_during_replay() {
    use taskmanager_core::{
        process::ProcessRow, settings::Motion, Pid, ProcessKey, ProcessTable, Reading, Snapshot,
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.enable_desktop(Some(Pid(1)));
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.show_self = false;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    state.set_page(Page::Processes);
    let sample = |generation, rate| {
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        let row = |pid, value| {
            let mut p = ProcessRow::new(ProcessKey::new(pid, 1), "Worker");
            p.cpu_pct = Reading::Value(10.);
            if generation > 1 {
                p.context_switches = Reading::Value(123456);
                p.switches_per_sec = value;
            }
            p
        };
        s.processes = Reading::Value(ProcessTable::new(vec![
            row(1, Reading::Value(999.)),
            row(2, rate),
            row(3, Reading::Value(0.)),
            row(4, Reading::Unavailable),
        ]));
        state.ingest(s.into());
    };
    sample(1, Reading::Unavailable);
    let mut h = Harness::with_state(state.clone());
    assert!(!h.visible("rank-context-toggle"));
    clock::advance(Duration::from_secs(1));
    sample(2, Reading::Value(231.5));
    h.frame();
    h.click("rank-context-toggle");
    assert_eq!(h.label_text("rank-switches-pid-0"), "PID 2");
    assert_eq!(h.label_text("rank-switches-value-0"), "231.5");
    assert_eq!(h.label_text("rank-switches-value-1"), "0.0");
    assert!(!h.visible("rank-switches-2"));
    assert_eq!(h.rect("rank-switches-meter-0").height, 6.);
    h.click("status-record");
    clock::advance(Duration::from_secs(1));
    sample(3, Reading::Unavailable);
    h.frame();
    assert_eq!(h.label_text("rank-switches-pid-0"), "PID 3");
    h.click("status-stop");
    h.click("status-play");
    assert_eq!(h.label_text("rank-switches-value-0"), "999.0");
    assert_eq!(h.label_text("rank-switches-value-1"), "231.5");
    h.click("rank-switches-1");
    h.click("process-properties");
    assert_eq!(h.label_text("property-switch-rate"), "231.5");
    assert_eq!(
        h.tooltip("property-switch-rate").as_deref(),
        Some("Cambios de contexto · 123 456")
    );
}
