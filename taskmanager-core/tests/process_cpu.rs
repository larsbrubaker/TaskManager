//! CPU time breakdown in the selected process panel, including legacy traces.
mod common;
use agg_gui::{clock, ui_thread, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{
    process::ProcessRow,
    settings::{DisplayFont, Motion},
    AppState, ProcessKey, ProcessTable,
    Reading::Value,
    Snapshot,
};

#[test]
fn properties_show_user_and_kernel_time_only_when_reported() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let key = ProcessKey::new(17, 421);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.display_font = DisplayFont::CascadiaCode;
    });
    let mut p = ProcessRow::new(key, "Compute");
    p.cpu_time = Value(Duration::from_millis(5112));
    p.started_unix_ms = Value(1_750_000_000_000);
    let mut json = serde_json::to_value(p).unwrap();
    assert!(json.get("cpu_split").is_none());
    let push = |json: &serde_json::Value, generation| {
        let p: ProcessRow = serde_json::from_value(json.clone()).unwrap();
        let recorded = serde_json::to_value(&p).unwrap();
        for field in ["unix_calls", "mach_calls"] {
            assert_eq!(recorded.get(field), json.get(field));
        }
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.processes = Value(ProcessTable::new(vec![p]));
        state.ingest(s.into());
    };
    push(&json, 1);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("process-properties");
    assert!(!h.visible("property-user-time"));
    assert_eq!(h.label_text("process-cpu-time"), "5 s");
    for width in [800., 980., 1100.] {
        h.size.width = width;
        h.frame();
        assert_eq!(
            h.property("property-start", "ellipsis_active"),
            "false",
            "{width}"
        );
    }
    let height = h.rect("process-table").height;
    json["cpu_split"] =
        serde_json::json!({"user":Duration::from_millis(5000),"kernel":Duration::from_millis(112)});
    push(&json, 2);
    h.frame();
    assert_eq!(h.label_text("property-user-time"), "5 s");
    assert_eq!(h.label_text("property-kernel-time"), "112 ms");
    assert_eq!(h.rect("process-table").height, height);
    assert_eq!(h.property("property-start", "ellipsis_active"), "false");
    assert!(h
        .tooltip("process-cpu-time")
        .unwrap()
        .contains("Kernel time"));
    json["cpu_split"] = serde_json::json!({"user":Duration::ZERO,"kernel":Duration::ZERO});
    json["cpu_time"] = serde_json::to_value(Value(Duration::ZERO)).unwrap();
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("property-user-time"), "0 s");
    assert_eq!(h.label_text("property-kernel-time"), "0 s");
}

#[test]
fn compact_spanish_cpu_properties_keep_their_values_inside_the_panel() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    let key = state
        .telemetry()
        .unwrap()
        .latest()
        .unwrap()
        .processes
        .value()
        .unwrap()
        .top_by_cpu(1)[0]
        .key;
    state.show_process(key);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("process-properties");
    if let Some(path) = std::env::var_os("TASKMANAGER_CPU_PROPERTIES") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(h.property("process-title", "ellipsis_active"), "false");
    assert_eq!(
        h.tooltip("process-properties").as_deref(),
        Some("Menos detalles")
    );
    assert_eq!(h.tooltip("process-copy").as_deref(), Some("Copiar ruta"));
    assert_eq!(h.property("process-end", "label"), "Finalizar tarea");
    assert_eq!(h.property("process-force", "label"), "Forzar salida");
    assert!(h
        .tooltip("process-cpu-time")
        .unwrap()
        .contains("Tiempo de usuario"));
    for id in ["property-user-time", "property-kernel-time"] {
        let r = h.rect(id);
        assert!(r.x + r.width <= 800., "{id} {r:?}");
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
    h.size.width = 1140.;
    h.frame();
    assert_eq!(h.property("process-properties", "label"), "Menos detalles");
    assert_eq!(h.property("process-copy", "label"), "Copiar ruta");
    h.size.width = 800.;
    h.frame();
    assert_eq!(h.property("process-title", "ellipsis_active"), "false");
    h.click("property-unix-toggle");
    assert_eq!(
        h.tooltip("property-mach-toggle").as_deref(),
        Some("Ver tiempo de CPU del usuario y del núcleo")
    );
    for id in ["property-unix-calls", "property-mach-calls"] {
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
    if let Some(path) = std::env::var_os("TASKMANAGER_CALLS_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    h.click("property-write-toggle");
    assert!(h.visible("property-unix-calls"));
    assert_eq!(
        h.tooltip("property-read-toggle").as_deref(),
        Some("Ver totales de lectura y escritura en disco")
    );
    for id in ["property-messages-received", "property-messages-sent"] {
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
    h.click("property-page-ins-toggle");
    assert_eq!(h.label_text("property-page-in-rate-caption"), "Pág./s");
    assert_eq!(
        h.property("property-page-in-rate", "ellipsis_active"),
        "false"
    );
    if let Some(path) = std::env::var_os("TASKMANAGER_MESSAGES_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn system_call_totals_follow_the_task_and_preserve_missing_recorded_values() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let key = ProcessKey::new(71, 824);
    let state = AppState::new();
    state.start_native(Default::default());
    state.set_page(taskmanager_core::Page::Processes);
    state.edit_settings(|p| p.motion = Motion::Fps60);
    let mut json = serde_json::to_value(ProcessRow::new(key, "Studio")).unwrap();
    assert!(json.get("unix_calls").is_none() && json.get("mach_calls").is_none());
    json["cpu_split"] =
        serde_json::json!({"user":Duration::from_secs(2),"kernel":Duration::from_secs(1)});
    let push = |json: &serde_json::Value, generation| {
        let p: ProcessRow = serde_json::from_value(json.clone()).unwrap();
        let recorded = serde_json::to_value(&p).unwrap();
        for field in ["unix_calls", "mach_calls"] {
            assert_eq!(recorded.get(field), json.get(field));
        }
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.processes = Value(ProcessTable::new(vec![p]));
        state.ingest(s.into());
    };
    push(&json, 1);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.click("process-properties");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(300);
    h.frame();
    assert!(!h.visible("property-unix-toggle"));
    let height = h.rect("process-table").height;
    json["unix_calls"] = serde_json::to_value(Value(4567u32)).unwrap();
    json["mach_calls"] = serde_json::to_value(Value(0u32)).unwrap();
    push(&json, 2);
    h.frame();
    assert!(h.visible("property-unix-toggle"));
    h.click("property-unix-toggle");
    wait(70);
    h.frame();
    assert!(h.visible("property-user-time"));
    h.click("property-mach-toggle");
    wait(100);
    h.frame();
    assert_eq!(h.label_text("property-user-time"), "2 s");
    h.click("property-mach-toggle");
    wait(230);
    h.frame();
    assert_eq!(h.label_text("property-unix-calls"), "4 567");
    assert_eq!(h.label_text("property-mach-calls"), "0");
    assert_eq!(h.rect("process-table").height, height);
    json.as_object_mut().unwrap().remove("mach_calls");
    push(&json, 3);
    h.frame();
    assert_eq!(h.label_text("property-mach-calls"), "Unavailable");
    state.edit_settings(|p| p.motion = Motion::Off);
    h.click("property-unix-toggle");
    assert_eq!(h.label_text("property-kernel-time"), "1 s");
}

#[test]
fn long_process_names_keep_the_pid_and_executable_visible() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Off);
    let key = ProcessKey::new(629401, 42);
    let path = "/Applications/Editor.app/Contents/Frameworks/Rendering Framework.framework/Versions/Current/Helpers/Web Renderer.app/Contents/MacOS/Renderer";
    let mut p = ProcessRow::new(
        key,
        "Editor Web Content Helper for the background rendering service",
    );
    p.exe = Some(path.into());
    let mut sample = Snapshot::new(clock::now());
    sample.generation = 1;
    sample.processes = Value(ProcessTable::new(vec![p]));
    state.ingest(sample.into());
    state.show_process(key);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    let shown = |id| {
        agg_gui::widget::find_widget_by_id(h.app.root(), id)
            .unwrap()
            .as_any()
            .unwrap()
            .downcast_ref::<agg_gui::Label>()
            .unwrap()
            .shown_text()
    };
    let title = shown("process-title");
    assert!(
        title.starts_with("Editor") && title.ends_with("(629401)"),
        "{title}"
    );
    let executable = shown("process-path");
    assert_ne!(executable, path);
    assert!(executable.ends_with("/Renderer"), "{executable}");
    assert_eq!(h.tooltip("process-path").as_deref(), Some(path));
}

#[test]
fn task_messages_reverse_together_and_preserve_recorded_gaps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let key = ProcessKey::new(37, 123);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|p| p.motion = Motion::Fps60);
    let mut row = ProcessRow::new(key, "Studio");
    row.disk_total_read = Value(1234);
    row.disk_total_written = Value(0);
    let push = |row: &ProcessRow, generation| {
        let json = serde_json::to_value(row).unwrap();
        for (key, reading) in [
            ("messages_sent", row.messages_sent),
            ("messages_received", row.messages_received),
        ] {
            assert_eq!(json.get(key).is_some(), reading.is_value());
        }
        let restored: ProcessRow = serde_json::from_value(json).unwrap();
        assert_eq!(restored, *row);
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.processes = Value(ProcessTable::new(vec![restored]));
        state.ingest(s.into());
    };
    push(&row, 1);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.click("process-properties");
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    wait(300);
    h.frame();
    assert!(!h.visible("property-read-toggle"));
    let height = h.rect("process-table").height;
    row.messages_received = Value(0);
    push(&row, 2);
    h.frame();
    h.click("property-read-toggle");
    wait(70);
    h.frame();
    assert_eq!(h.tooltip("property-read").as_deref(), Some("1 234 B"));
    h.click("property-write-toggle");
    wait(90);
    h.frame();
    assert!(!h.visible("property-messages-sent"));
    h.click("property-write-toggle");
    wait(100);
    h.frame();
    assert!(h.visible("property-read"));
    wait(17);
    h.frame();
    assert_eq!(h.label_text("property-messages-sent"), "Unavailable");
    assert_eq!(h.label_text("property-messages-received"), "0");
    row.messages_sent = Value(4729);
    push(&row, 3);
    wait(100);
    h.frame();
    assert_eq!(h.label_text("property-messages-sent"), "4 729");
    assert_eq!(h.rect("process-table").height, height);
    state.edit_settings(|p| p.motion = Motion::Off);
    h.click("property-read-toggle");
    assert_eq!(h.tooltip("property-written").as_deref(), Some("0 B"));
}

#[test]
fn compact_process_readings_fit_and_recover_full_labels_on_resize() {
    use taskmanager_core::language::Language;
    let _clock = clock::scoped_virtual(None);
    for lang in [Language::Spanish, Language::English] {
        for font in [DisplayFont::NotoSans, DisplayFont::CascadiaCode] {
            ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
            let state = AppState::new();
            state.start_interactive_demo();
            state.edit_settings(|s| {
                s.language = lang;
                s.display_font = font;
                s.motion = Motion::Off;
            });
            let mut h = Harness::with_state(state);
            h.click("top-process-0");
            h.click("process-properties");
            let ids = [
                "property-start",
                "process-peak",
                "process-disk-read",
                "process-disk-write",
                "process-net-in",
                "process-net-out",
            ];
            let mut tips = vec![];
            for width in [1340., 800., 980., 1100., 1340.] {
                h.size = Size::new(width, 600.);
                h.frame();
                for id in ids.into_iter().chain(["process-status"]) {
                    assert_eq!(
                        h.property(id, "ellipsis_active"),
                        "false",
                        "{width} {font:?} {lang:?} {id}: {}",
                        h.label_text(id)
                    );
                }
                let current: Vec<_> = ids.iter().map(|id| h.tooltip(id).unwrap()).collect();
                if tips.is_empty() {
                    tips = current.clone();
                }
                assert_eq!(current, tips);
                assert!(tips[0].ends_with(" UTC"));
                if width == 1340. {
                    for (id, tip) in ids.iter().zip(&tips) {
                        assert_eq!(&h.label_text(id), tip);
                    }
                }
                if width == 800. {
                    assert!(h.label_text("property-start").contains(&tips[0][..19]));
                    for (id, tip) in ids[2..].iter().zip(&tips[2..]) {
                        let number = tip.split_whitespace().nth(1).unwrap();
                        assert!(h.label_text(id).contains(number), "{id}");
                    }
                    if let Some(prefix) = std::env::var_os("TASKMANAGER_COMPACT_DETAILS") {
                        let mut fb = agg_gui::Framebuffer::new(800, 600);
                        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
                        std::fs::write(
                            format!("{}-{lang:?}-{font:?}.png", prefix.to_string_lossy()),
                            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600)
                                .unwrap(),
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
}

#[test]
fn compact_process_rates_keep_directions_stable_as_load_changes() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let key = ProcessKey::new(17, 22);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.display_font = DisplayFont::CascadiaCode;
    });
    let push = |rate, generation| {
        let mut p = ProcessRow::new(key, "Monitor");
        p.peak_memory = Value(1023 * 1024 * 1024);
        p.disk_read_bps = rate;
        p.disk_write_bps = rate;
        p.net_rx_bps = rate;
        p.net_tx_bps = rate;
        let mut snapshot = Snapshot::new(clock::now());
        snapshot.generation = generation;
        snapshot.processes = Value(ProcessTable::new(vec![p]));
        state.ingest(snapshot.into());
    };
    push(Value(0.), 1);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    let ids = [
        "process-disk-read",
        "process-disk-write",
        "process-net-in",
        "process-net-out",
    ];
    let directions = |h: &Harness| {
        ids.map(|id| {
            h.label_text(id)
                .split_whitespace()
                .next()
                .unwrap()
                .to_owned()
        })
    };
    let first = directions(&h);
    assert_ne!(first[0], first[1]);
    assert_ne!(first[2], first[3]);
    for (i, rate) in [
        Value(12.3 * 1024. * 1024.),
        taskmanager_core::Reading::Unavailable,
        taskmanager_core::Reading::Unsupported,
        Value(0.),
    ]
    .into_iter()
    .enumerate()
    {
        push(rate, 2 + i as u64);
        h.frame();
        assert_eq!(directions(&h), first);
        for id in ids.into_iter().chain(["process-peak"]) {
            assert_eq!(
                h.property(id, "ellipsis_active"),
                "false",
                "{id}: {}",
                h.label_text(id)
            );
        }
        if i == 1 {
            assert!(h
                .tooltip("process-disk-write")
                .unwrap()
                .ends_with("Unavailable"));
        }
        if i == 2 {
            assert!(h.label_text("process-net-in").ends_with('—'));
        }
    }
}

#[test]
fn page_ins_fade_independently_and_follow_the_recorded_process() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let key = ProcessKey::new(32, 100);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|s| s.motion = Motion::Fps60);
    let mut row = ProcessRow::new(key, "Editor");
    row.context_switches = Value(15);
    row.switches_per_sec = Value(3.);
    let push = |generation, total: Option<u64>, rate: Option<f64>| {
        let mut json = serde_json::to_value(&row).unwrap();
        if let Some(n) = total {
            json["page_ins"] = serde_json::to_value(Value(n)).unwrap();
        }
        if let Some(n) = rate {
            json["page_ins_per_sec"] = serde_json::to_value(Value(n)).unwrap();
        }
        let restored: ProcessRow = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&restored).unwrap(), json);
        let mut s = Snapshot::new(clock::now());
        s.generation = generation;
        s.processes = Value(ProcessTable::new(vec![restored]));
        state.ingest(s.into());
    };
    push(1, None, None);
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    let wait = |ms| clock::advance(Duration::from_millis(ms));
    h.frame();
    h.click("process-properties");
    wait(300);
    h.frame();
    let height = h.rect("process-table").height;
    let toggle = "property-page-ins-toggle";
    assert!(!h.visible(toggle));
    push(2, Some(1234), None);
    h.frame();
    h.click(toggle);
    wait(65);
    h.frame();
    assert_eq!(h.label_text("property-switch-rate"), "3.0");
    h.click(toggle);
    wait(95);
    h.frame();
    assert!(!h.visible("property-page-in-rate"));
    h.click(toggle);
    wait(120);
    h.frame();
    assert_eq!(h.label_text("property-page-in-rate"), "Unavailable");
    assert_eq!(
        h.tooltip("property-page-in-rate").as_deref(),
        Some("Page ins · 1 234")
    );
    push(3, Some(1239), Some(2.5));
    wait(100);
    h.frame();
    assert_eq!(h.label_text("property-page-in-rate"), "2.5");
    h.size.width = 1100.;
    h.frame();
    assert_eq!(
        h.label_text("property-page-in-rate-caption"),
        "Page ins/sec"
    );
    h.size.width = 800.;
    h.frame();
    assert_eq!(h.rect("process-table").height, height);
    state.edit_settings(|s| {
        s.motion = Motion::Off;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    h.frame();
    assert_eq!(
        h.tooltip("property-page-in-rate").as_deref(),
        Some("Páginas leídas · 1 239")
    );
    h.click(toggle);
    assert_eq!(h.label_text("property-switch-rate"), "3.0");
    h.click(toggle);
    push(4, None, None);
    h.frame();
    assert!(!h.visible(toggle));
    assert_eq!(h.label_text("property-switch-rate"), "3.0");
}

#[test]
fn windows_io_operations_survive_replay_and_fade_as_a_pair() {
    use taskmanager_core::language::Language;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _time = clock::scoped_virtual(None);
    let key = ProcessKey::new(37, 123);
    let state = AppState::new();
    state.start_native(Default::default());
    state.edit_settings(|p| {
        p.motion = Motion::Fps60;
        p.language = Language::Spanish;
    });
    let mut row = ProcessRow::new(key, "Studio");
    row.disk_total_read = Value(1234);
    row.disk_total_written = Value(0);
    let mut json = serde_json::to_value(row).unwrap();
    assert!(json.get("io_operations").is_none());
    json["cpu_split"] =
        serde_json::json!({"user":Duration::from_secs(5),"kernel":Duration::from_secs(1)});
    json["io_operations"] = serde_json::json!([4294967297u64, 0]);
    let restored: ProcessRow = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&restored).unwrap()["io_operations"],
        json["io_operations"]
    );
    let mut s = Snapshot::new(clock::now());
    s.generation = 1;
    s.processes = Value(ProcessTable::new(vec![restored]));
    state.ingest(s.into());
    state.show_process(key);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    h.frame();
    h.click("process-properties");
    clock::advance(Duration::from_millis(300));
    h.frame();
    let height = h.rect("process-table").height;
    assert_eq!(
        h.tooltip("property-read-toggle").as_deref(),
        Some("Ver operaciones de lectura y escritura")
    );
    h.click("property-write-toggle");
    clock::advance(Duration::from_millis(100));
    h.frame();
    assert!(h.visible("property-read") && h.visible("property-written"));
    clock::advance(Duration::from_millis(120));
    h.frame();
    assert_eq!(h.label_text("property-read-ops-caption"), "Lecturas");
    assert_eq!(h.label_text("property-write-ops-caption"), "Escrituras");
    assert_eq!(
        h.tooltip("property-read-ops").as_deref(),
        Some("4 294 967 297")
    );
    assert_eq!(h.label_text("property-write-ops"), "0");
    for id in ["property-read-ops", "property-write-ops"] {
        assert_eq!(h.property(id, "ellipsis_active"), "false");
    }
    assert_eq!(h.rect("process-table").height, height);
    if let Some(path) = std::env::var_os("TASKMANAGER_IO_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            path,
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
    state.edit_settings(|p| p.motion = Motion::Off);
    h.click("property-read-toggle");
    assert_eq!(h.tooltip("property-read").as_deref(), Some("1 234 B"));
    assert_eq!(h.tooltip("property-written").as_deref(), Some("0 B"));
}

#[test]
fn linux_io_calls_keep_their_meaning_with_or_without_storage_accounting() {
    use taskmanager_core::language::Language;
    let _time = clock::scoped_virtual(None);
    for storage in [true, false] {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        let key = ProcessKey::new(17, 444);
        let state = AppState::new();
        state.start_native(Default::default());
        state.edit_settings(|s| {
            s.motion = Motion::Off;
            s.language = Language::Spanish;
        });
        let mut row = ProcessRow::new(key, "Editor");
        if storage {
            row.disk_total_read = Value(0);
            row.disk_total_written = Value(4096);
        }
        let mut json = serde_json::to_value(row).unwrap();
        assert!(json.get("io_syscalls").is_none());
        json["io_syscalls"] = serde_json::json!([0, 4294967298u64]);
        json["cpu_split"] =
            serde_json::json!({"user":Duration::from_secs(5),"kernel":Duration::from_secs(1)});
        let row: ProcessRow = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&row).unwrap()["io_syscalls"],
            json["io_syscalls"]
        );
        let mut s = Snapshot::new(clock::now());
        s.generation = 1;
        s.processes = Value(ProcessTable::new(vec![row]));
        state.ingest(s.into());
        state.show_process(key);
        let mut h = Harness::with_state(state);
        h.size = Size::new(800., 600.);
        h.frame();
        h.click("process-properties");
        assert_eq!(h.visible("property-read-toggle"), storage);
        if storage {
            assert_eq!(
                h.tooltip("property-read-toggle").as_deref(),
                Some("Ver llamadas de lectura y escritura")
            );
            h.click("property-read-toggle");
        }
        assert_eq!(
            h.tooltip("property-read-ops-caption").as_deref(),
            Some("Llamadas de lectura desde el inicio")
        );
        assert_eq!(h.label_text("property-read-ops"), "0");
        assert_eq!(h.label_text("property-write-ops"), "4 294 967 298");
        assert_eq!(h.property("property-write-ops", "ellipsis_active"), "false");
        if storage {
            h.click("property-write-toggle");
            assert_eq!(h.tooltip("property-written").as_deref(), Some("4 096 B"));
        }
    }
}
