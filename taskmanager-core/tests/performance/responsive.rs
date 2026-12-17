//! Resizing a paused detail page must reflow readings without another sample.
use super::*;

#[test]
fn readings_reflow_in_place() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        state.tick_demo();
    }
    let mut h = Harness::with_state(state.clone());
    for (card, first, last) in [
        ("cpu-meter", "Processes", "Physical cores"),
        ("gpu-meter", "Cores", "Maximum"),
        ("npu", "Hardware blocks", "Peak"),
        ("disk", "Capacity", "Total written"),
        ("network", "Interface", "Sent"),
    ] {
        state.set_page(Page::Summary);
        h.size = Size::new(1200., 760.);
        h.frame();
        h.click(&format!("summary-{card}"));
        clock::advance(Duration::from_millis(500));
        h.frame();
        let names = [first, last].map(|key| format!("stat-{key}"));
        let wide = names.each_ref().map(|name| h.rect(name));
        h.size = Size::new(800., 600.);
        h.frame();
        h.app.on_mouse_wheel(640., 400., -1800.);
        clock::advance(Duration::from_millis(500));
        h.frame();
        preview(&mut h, card);
        if card == "disk" {
            assert_eq!(h.label_text("stat-Block size"), "4 096 B");
            assert_eq!(
                h.tooltip("stat-Block size").as_deref(),
                Some("4 096 B · Size of one logical block on this drive")
            );
            full_label(&h, "stat-Block size");
            for pair in [
                ["Total read", "Total written"],
                ["Avg read size", "Avg write size"],
            ] {
                let [left, right] = pair.map(|key| h.rect(&format!("stat-{key}")));
                assert_eq!(left.y, right.y);
            }
        }
        if card == "network" {
            assert_eq!(h.label_text("stat-MTU"), "1 500 B");
            assert_eq!(
                h.tooltip("stat-MTU").as_deref(),
                Some("1 500 B · Maximum transmission unit configured for this interface")
            );
            for name in ["stat-Avg packet in", "stat-Avg packet out"] {
                assert!(h.label_text(name).ends_with(" B"));
                assert!(h.rect(name).width >= 96.);
            }
            assert_eq!(h.label_text("stat-Receive drops"), "0");
            assert_eq!(h.label_text("stat-Send drops"), "0");
            assert!(h.rect("link-send-rate").width >= 78.);
            assert!(h.rect("link-receive-rate").width >= 78.);
            assert!(h.rect("stat-Hardware address").width >= 133.);
            assert!(h.rect("stat-IPv6").width >= 218.);
        }
        for name in &names {
            let r = h.rect(name);
            assert!(r.width >= 96. && r.x + r.width <= 800., "{name} {r:?}");
        }
        h.size = Size::new(1200., 760.);
        h.frame();
        for (name, original) in names.iter().zip(wide) {
            let r = h.rect(name);
            assert_eq!((r.x, r.width), (original.x, original.width), "{name}");
        }
    }
}

pub(super) fn preview(h: &mut Harness, card: &str) {
    if let Some(dir) = std::env::var_os("TASKMANAGER_DETAIL_PREVIEW") {
        let mut fb = agg_gui::Framebuffer::new(800, 600);
        h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
        std::fs::write(
            std::path::Path::new(&dir).join(format!("detail-{card}.png")),
            agg_gui::screenshot::encode_png_rgba(&fb.pixels_flipped(), 800, 600).unwrap(),
        )
        .unwrap();
    }
}

fn full_label(h: &Harness, id: &str) {
    let label = agg_gui::widget::find_widget_by_id(h.app.root(), id)
        .unwrap()
        .as_any()
        .unwrap()
        .downcast_ref::<agg_gui::Label>()
        .unwrap();
    assert_eq!(
        label.shown_text(),
        label.text_str(),
        "{id} {:?}",
        h.rect(id)
    );
    assert!(
        h.rect(id).x + h.rect(id).width <= h.size.width - 14.,
        "{id}"
    );
}

#[test]
fn chart_captions_fit_with_live_values_and_return_to_pairs_on_resize() {
    use taskmanager_core::{
        language::Language,
        settings::{DisplayFont, Spacing},
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    let mut h = Harness::with_state(state.clone());
    for (device, first, second) in [
        (SeriesId::GpuUtil("gpu0".into()), "gpu-Decode", "gpu-Encode"),
        (
            SeriesId::DiskRead("disk0".into()),
            "disk-activity",
            "disk-response",
        ),
    ] {
        state.show_performance(device);
        for language in [Language::English, Language::Spanish] {
            for font in [DisplayFont::NotoSans, DisplayFont::CascadiaCode] {
                state.edit_settings(|s| {
                    s.language = language;
                    s.display_font = font;
                    s.compress = true;
                    s.spacing = Spacing::Px4;
                });
                h.size = Size::new(800., 600.);
                h.frame();
                let plot = format!("{second}-plot");
                let initial = h.rect(&plot);
                for _ in 0..2 {
                    clock::advance(Duration::from_secs(1));
                    state.tick_demo();
                    h.frame();
                    for id in [first, second] {
                        full_label(&h, &format!("{id}-caption"));
                        full_label(&h, id);
                    }
                    if first == "disk-activity" {
                        full_label(&h, "stat-Block size");
                        if language == Language::Spanish {
                            assert_eq!(
                                h.tooltip("stat-Block size").as_deref(),
                                Some("4 096 B · Tamaño de un bloque lógico de esta unidad")
                            );
                        }
                        full_label(&h, "disk-in-flight-caption");
                        full_label(&h, "disk-in-flight");
                        full_label(&h, "disk-queue-caption");
                        full_label(&h, "disk-queue");
                        for id in [
                            "stat-Read",
                            "stat-Write",
                            "stat-Read IOPS",
                            "stat-Write IOPS",
                            "transfer-window",
                        ] {
                            full_label(&h, id);
                        }
                    }
                    full_label(&h, "performance-title");
                    full_label(&h, "performance-value");
                    full_label(&h, "performance-subtitle");
                    if first == "gpu-Decode" {
                        full_label(&h, "gpu-window");
                    }
                    assert_eq!(initial, h.rect(&plot));
                    assert!(initial.height >= 60.);
                }
                if font == DisplayFont::CascadiaCode {
                    preview(&mut h, &format!("{first}-{language:?}"));
                }
                if first == "gpu-Decode" {
                    h.size.width = 980.;
                    h.frame();
                    full_label(&h, "gpu-window");
                }
                h.size.width = 1100.;
                h.frame();
                assert_eq!(h.rect(first).y, h.rect(second).y);
                assert!(h.rect(first).x < h.rect(second).x);
            }
        }
    }
}

#[test]
fn compact_cpu_tabs_keep_the_model_and_time_range_visible() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.show_performance(SeriesId::CpuTotal);
    let mut h = Harness::with_state(state.clone());
    h.size = Size::new(800., 600.);
    for language in [
        taskmanager_core::language::Language::English,
        taskmanager_core::language::Language::Spanish,
    ] {
        state.edit_settings(|s| {
            s.language = language;
            s.spacing = taskmanager_core::settings::Spacing::Px4;
            s.compress = true;
        });
        h.frame();
        h.click("cpu-overall");
        preview(&mut h, &format!("cpu-{language:?}"));
        full_label(&h, "performance-subtitle");
        full_label(&h, "performance-window");
        let tab = h.rect("cpu-mode");
        assert!(tab.x + tab.width <= 770., "{tab:?}");
        h.click("cpu-mode");
        assert!(h.visible("core-0"));
        h.click("cpu-overall");
    }
}

#[test]
fn network_packet_pairs_stay_together_and_leave_room_for_both_plots() {
    use taskmanager_core::{
        language::Language,
        settings::{DisplayFont, Motion, Spacing},
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.language = Language::Spanish;
        p.motion = Motion::Off;
        p.display_font = DisplayFont::CascadiaCode;
        p.spacing = Spacing::Px4;
        p.compress = true;
    });
    state.show_performance(SeriesId::NetRx("en0".into()));
    let mut h = Harness::with_state(state);
    for width in [800., 1100., 800.] {
        h.size = Size::new(width, 600.);
        h.frame();
        if width == 800. {
            preview(&mut h, "network-plots");
        }
        for id in ["stat-Packets in/s", "stat-Packets out/s"] {
            full_label(&h, id);
        }
        assert!(h
            .tooltip("stat-Send drops")
            .unwrap()
            .contains("Paquetes descartados"));
        for plot in ["network-throughput-plot", "network-packets-plot"] {
            let r = h.rect(plot);
            assert!(r.height >= 76., "{plot} {r:?}");
        }
        assert!(h
            .tooltip("stat-Avg packet in")
            .unwrap()
            .contains("Promedio de bytes por paquete"));
        assert!(h
            .tooltip("stat-MTU")
            .unwrap()
            .contains("Unidad máxima de transmisión"));
        for [a, b] in [
            ["Avg packet in", "Avg packet out"],
            ["Packets received", "Packets sent"],
            ["Receive errors", "Send errors"],
            ["Receive drops", "Send drops"],
        ] {
            assert_eq!(
                h.rect(&format!("stat-{a}")).y,
                h.rect(&format!("stat-{b}")).y,
                "{a} and {b}"
            );
        }
        h.app.on_mouse_wheel(640., 400., -1800.);
        h.frame();
        if width == 800. {
            preview(&mut h, "network-drops");
        }
    }
}

// The software harness uses per-label buffers. Their allocation records
// whether the paint traversal actually reached a label after layout.
fn painted(h: &mut Harness, id: &str) -> bool {
    agg_gui::widget::find_widget_by_id_mut(h.app.root_mut(), id)
        .unwrap()
        .backbuffer_cache_mut()
        .unwrap()
        .pixels
        .is_some()
}

#[test]
fn stats_wait_for_viewport_then_paint_on_scroll_without_a_sample() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_demo();
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.state.set_page(Page::Performance);
    h.frame();
    clock::advance(Duration::from_millis(500));
    h.frame();
    let id = "stat-Virtualization";
    let r = h.rect(id);
    assert!(r.y + r.height < 0., "{r:?}");
    assert!(!painted(&mut h, id), "hidden value was rasterized");
    h.app.on_mouse_wheel(640., 400., -2400.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    let r = h.rect(id);
    assert!(r.y > 36. && r.y + r.height < 546., "{r:?}");
    assert!(painted(&mut h, id));
    assert_eq!(h.label_text(id), "Supported");
}

#[test]
fn large_cpu_grid_defers_hidden_titles_and_scrolls_to_the_latest_sample() {
    use std::sync::Arc;
    use taskmanager_core::{telemetry::CoreSample, MachineInfo, Reading, Snapshot};
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for page in [Page::Performance, Page::Processor] {
        let state = AppState::new();
        let mut machine = MachineInfo::default();
        machine.cpu.logical_cores = 128;
        state.start_native(Arc::new(machine));
        let sample = |generation, usage| {
            let mut data = Snapshot::new(clock::now());
            data.generation = generation;
            data.cpu.total_pct = Reading::Value(usage);
            data.cpu.per_cpu = vec![
                CoreSample {
                    util_pct: Reading::Value(usage),
                    kernel_pct: Reading::Value(2.),
                };
                128
            ];
            state.ingest(Arc::new(data));
        };
        sample(1, 15.);
        state.set_page(page);
        let mut h = Harness::with_state(state.clone());
        if page == Page::Performance {
            assert!(h.visible("core-0-plot"));
        }
        clock::advance(Duration::from_secs(1));
        sample(2, 42.);
        h.frame();
        assert!(painted(&mut h, "core-0"));
        assert!(h.rect("core-127").y < 0.);
        assert!(!painted(&mut h, "core-127"), "{page:?}");
        h.app.on_mouse_wheel(760., 340., -12000.);
        clock::advance(Duration::from_millis(500));
        h.frame();
        let r = h.rect("core-127");
        assert!(
            r.y > 32. && r.y + r.height < h.size.height - 54.,
            "{page:?} {r:?}"
        );
        assert!(painted(&mut h, "core-127"));
        assert!(h.label_text("core-127").contains("42.0%"));
    }
}

#[test]
fn accelerator_charts_share_extra_height_and_shrink_without_a_sample() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    let mut h = Harness::with_state(state.clone());
    for (device, plots, footer) in [
        (
            SeriesId::GpuUtil("gpu0".into()),
            &[
                "gpu-util-plot",
                "gpu-memory-plot",
                "gpu-renderer-plot",
                "gpu-Decode-plot",
            ][..],
            "stat-Maximum",
        ),
        (
            SeriesId::NpuActive("ane0".into()),
            &["npu-active-plot", "npu-power-plot"][..],
            "stat-Peak",
        ),
    ] {
        state.show_performance(device);
        h.size = Size::new(1242., 791.);
        h.frame();
        let initial: Vec<_> = plots.iter().map(|name| h.rect(name)).collect();
        let baseline = h.rect(footer);
        h.size.height += 300.;
        h.frame();
        for (plot, r) in plots.iter().zip(&initial) {
            let tall = h.rect(plot);
            assert!(
                tall.height >= r.height + 95.,
                "{plot} did not grow: {r:?} -> {tall:?}"
            );
            assert_eq!(tall.width, r.width);
        }
        let bottom = h.rect(footer);
        assert!(
            (bottom.y - baseline.y).abs() < 4.,
            "{footer} drifted: {baseline:?} to {bottom:?}"
        );
        assert!((44. ..110.).contains(&bottom.y), "{footer} {bottom:?}");
        h.size = Size::new(800., 1250.);
        h.frame();
        let narrow = h.rect(footer);
        assert!(
            (44. ..110.).contains(&narrow.y),
            "{footer} at narrow width {narrow:?}"
        );
        state.set_sidebar_visible(false);
        h.frame();
        let expanded = h.rect(footer);
        assert!(
            (44. ..110.).contains(&expanded.y),
            "{footer} without sidebar {expanded:?}"
        );
        state.set_sidebar_visible(true);
        h.size = Size::new(1242., 791.);
        h.frame();
        for (plot, r) in plots.iter().zip(&initial) {
            assert_eq!(h.rect(plot), *r);
        }
    }
}

#[test]
fn processor_scales_the_core_and_engine_plots_without_a_new_sample() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|s| s.motion = taskmanager_core::settings::Motion::Off);
    state.set_page(Page::Processor);
    let mut h = Harness::with_state(state);
    let mut measure = |width, height| {
        h.size = Size::new(width, height);
        h.frame();
        let cpu = h.rect("processor-class-0");
        let engine = h.rect("processor-gpu-0");
        let first = h.rect("core-0");
        let next = h.rect("core-2");
        let meter = h.rect("cluster-active-0");
        let tiler = h.rect("processor-0-gpu-tiler-plot");
        assert_eq!(first.y, h.rect("core-4").y);
        assert_eq!(engine.y, h.rect("processor-video-0").y);
        assert!((46. ..=56.).contains(&engine.y), "{height} {engine:?}");
        assert!(tiler.y > engine.y && tiler.height > 40.);
        h.app.on_mouse_wheel(550., 360., -500.);
        clock::advance(Duration::from_millis(500));
        h.frame();
        assert_eq!(
            engine,
            h.rect("processor-gpu-0"),
            "unexpected scroll at {height}"
        );
        if let Some(dir) = std::env::var_os("TASKMANAGER_PROCESSOR_LAYOUT") {
            let mut fb = agg_gui::Framebuffer::new(width as u32, height as u32);
            h.app.paint(&mut agg_gui::GfxCtx::new(&mut fb));
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("processor-{height}.png")),
                agg_gui::screenshot::encode_png_rgba(
                    &fb.pixels_flipped(),
                    width as u32,
                    height as u32,
                )
                .unwrap(),
            )
            .unwrap();
        }
        [
            cpu.height,
            tiler.height,
            first.y - next.y,
            cpu.y + cpu.height - meter.y,
        ]
    };
    let initial = measure(1242., 791.);
    let tall = measure(1242., 1050.);
    for (large, small) in tall.into_iter().zip(initial) {
        assert!(large > small + 40., "{initial:?} -> {tall:?}");
    }
    measure(800., 600.);
    assert_eq!(initial, measure(1242., 791.));
}

#[test]
fn processor_scales_captions_at_minimum_width() {
    use taskmanager_core::{
        language::Language,
        settings::{DisplayFont, Motion},
    };
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.set_page(Page::Processor);
    let mut h = Harness::with_state(state.clone());
    for language in [Language::English, Language::Spanish] {
        for font in [DisplayFont::NotoSans, DisplayFont::CascadiaCode] {
            state.edit_settings(|s| {
                s.language = language;
                s.display_font = font;
                s.motion = Motion::Off;
            });
            h.size = Size::new(800., 600.);
            h.frame();
            for id in [
                "core-4",
                "core-9",
                "processor-0-gpu-Decode-name",
                "processor-0-gpu-Encode-name",
                "processor-0-gpu-tiler-name",
                "processor-0-gpu-renderer-name",
            ] {
                full_label(&h, id);
            }
            assert!(h.label_text("core-4").starts_with("#4 "));
            assert!(h.tooltip("core-4").unwrap().starts_with("CPU 4"));
            h.size.width = 1242.;
            h.frame();
            assert!(h.label_text("core-4").starts_with("CPU 4"));
        }
    }
}
