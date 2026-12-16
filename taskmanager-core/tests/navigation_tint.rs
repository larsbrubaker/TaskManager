//! The selection fill and its marker should travel as one on both test and category lists.
mod common;
use agg_gui::{clock, ui_thread, Framebuffer, GfxCtx, Size};
use common::Harness;
use std::time::Duration;
use taskmanager_core::{settings::Motion, AppState, Page, ThemeChoice};

fn tint(h: &mut Harness, marker: &str) -> [u8; 3] {
    let r = h.rect(marker);
    let mut fb = Framebuffer::new(1100, 700);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    let x = (r.x + 8.) as usize;
    let y = (700. - r.y - r.height / 2.) as usize;
    let index = (y * 1100 + x) * 4;
    fb.pixels_flipped()[index..index + 3].try_into().unwrap()
}

#[test]
fn selection_fill_stays_with_the_marker_during_reversal() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (page, marker, first, last) in [
        (
            Page::SystemInfo,
            "category-marker",
            "category-0",
            "category-5",
        ),
        (
            Page::Benchmarks,
            "bench-marker",
            "bench-mode-0",
            "bench-mode-2",
        ),
    ] {
        for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
            let state = AppState::new();
            state.start_interactive_demo();
            state.set_page(page);
            state.edit_settings(|s| {
                s.motion = Motion::Fps60;
                s.theme = theme;
            });
            let mut h = Harness::with_state(state);
            h.size = Size::new(1100., 700.);
            h.frame();
            let selected = tint(&mut h, marker);
            let plain = tint(&mut h, last);
            assert_ne!(selected, plain, "{page:?} selection must be visible");
            let top = h.rect(marker).y;
            h.click(last);
            h.app.on_mouse_move(0., 0.);
            h.frame();
            assert_eq!(tint(&mut h, marker), selected, "{page:?} start");
            assert_eq!(tint(&mut h, last), plain, "{page:?} no second highlight");
            clock::advance(Duration::from_millis(65));
            h.frame();
            let mid = h.rect(marker).y;
            assert!(mid < top && mid > h.rect(last).y);
            assert_eq!(tint(&mut h, marker), selected, "{page:?} in flight");
            assert_eq!(tint(&mut h, first), plain, "{page:?} no trail");
            h.click(first);
            h.app.on_mouse_move(0., 0.);
            h.frame();
            assert_eq!(h.rect(marker).y, mid);
            assert_eq!(tint(&mut h, marker), selected, "{page:?} reversal");
            h.state.edit_settings(|s| s.motion = Motion::Off);
            h.frame();
            assert_eq!(h.rect(marker).y, top);
            assert_eq!(tint(&mut h, marker), selected, "{page:?} settled");
        }
    }
}

/// Sample inside the left border, away from text, rounded corners and
/// thumbnails. Count how much of each card carries the selection color.
fn device_fill(h: &mut Harness, selected: [u8; 3]) -> [usize; 2] {
    let mut fb = Framebuffer::new(h.size.width as u32, h.size.height as u32);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    ["device-cpu", "device-memory"].map(|id| {
        let r = h.rect(id);
        let x = (r.x + 6.) as usize;
        (8..r.height as usize - 8)
            .filter(|dy| {
                let at = 4 * ((r.y as usize + dy) * h.size.width as usize + x);
                fb.pixels()[at..at + 3] == selected
            })
            .count()
    })
}

#[test]
fn device_color_follows_marker_through_samples_reversals_and_motion_off() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        let state = AppState::new();
        state.start_interactive_demo();
        state.show_performance(taskmanager_core::SeriesId::CpuTotal);
        state.edit_settings(|p| {
            p.theme = theme;
            p.motion = Motion::Fps60;
        });
        let mut h = Harness::with_state(state);
        h.size = Size::new(1100., 700.);
        h.frame();
        let selected = tint(&mut h, "device-cpu");
        let start = device_fill(&mut h, selected);
        assert!(start[0] > 50 && start[1] == 0, "{start:?}");
        let top = h.rect("device-marker").y;
        let change = |h: &mut Harness, id| {
            h.click(id);
            h.app.on_mouse_move(0., 0.);
            h.frame();
        };
        change(&mut h, "device-memory");
        assert_eq!(device_fill(&mut h, selected), start, "selection jumped");
        clock::advance(Duration::from_millis(52));
        h.frame();
        let mid = device_fill(&mut h, selected);
        let travel = top - h.rect("device-marker").y;
        assert!(mid[0] > 0 && mid[1] > 0, "{mid:?}");
        assert!(
            (mid[1] as f64 + 10. - travel).abs() < 3.,
            "{mid:?}, {travel}"
        );
        h.state.tick_demo();
        h.frame();
        assert_eq!(device_fill(&mut h, selected), mid);
        change(&mut h, "device-cpu");
        assert_eq!(device_fill(&mut h, selected), mid);
        clock::advance(Duration::from_millis(35));
        h.frame();
        assert!(device_fill(&mut h, selected)[0] > mid[0]);
        h.state.edit_settings(|p| p.motion = Motion::Off);
        h.frame();
        assert_eq!(device_fill(&mut h, selected), start);
        change(&mut h, "device-memory");
        assert_eq!(device_fill(&mut h, selected), [0, start[0]]);
    }
}

#[test]
fn long_device_jump_starts_gently_and_scrolls_in_step_at_30_fps() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.motion = Motion::Fps30);
    state.show_performance(taskmanager_core::SeriesId::CpuTotal);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    let top = h.rect("device-marker").y;
    let from = h.rect("device-thermals").y;
    h.state
        .show_performance(taskmanager_core::SeriesId::Sensor("system/fan-0".into()));
    h.frame();
    assert_eq!(h.rect("device-marker").y, top);
    let mut samples = Vec::new();
    for _ in 0..12 {
        clock::advance(Duration::from_nanos(33_333_334));
        h.frame();
        let pos = top - h.rect("device-marker").y;
        let offset = h.rect("device-thermals").y - from;
        samples.push((pos, offset));
    }
    let (travel, scroll) = *samples.last().unwrap();
    assert!(travel > 300. && scroll > 100., "{samples:?}");
    assert!(
        samples[0].0 > 0. && samples[0].0 < 84.,
        "jumped a whole row: {samples:?}"
    );
    assert!(samples.windows(2).all(|r| r[0].0 <= r[1].0 + 1.));
    for (pos, offset) in samples {
        assert!(
            (offset - scroll * pos / travel).abs() < 2.,
            "viewport drifted at {pos} / {travel}"
        );
    }
    let fan = h.rect("device-sensor-system/fan-0");
    let marker = h.rect("device-marker");
    assert!((fan.y + fan.height / 2. - marker.y - marker.height / 2.).abs() < 1.);
}

#[test]
fn automatic_reveal_clears_scroll_fades_and_keeps_the_card_readable() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| p.motion = Motion::Off);
    state.show_performance(taskmanager_core::SeriesId::CpuTotal);
    let mut h = Harness::with_state(state);
    h.size = Size::new(800., 600.);
    h.frame();
    let first = h.rect("device-cpu");
    let top = first.y + first.height;
    let fade = agg_gui::current_scroll_style().fade_size;
    h.state
        .show_performance(taskmanager_core::SeriesId::Sensor("system/fan-0".into()));
    h.frame();
    let fan = h.rect("device-sensor-system/fan-0");
    assert!(
        fan.y >= 36. + 12. + fade,
        "fan reading in bottom fade {fan:?}"
    );
    h.state
        .show_performance(taskmanager_core::SeriesId::MemoryUsed);
    h.frame();
    let memory = h.rect("device-memory");
    assert!(
        memory.y + memory.height <= top - fade,
        "title in top fade {memory:?}"
    );
}

fn switching() -> Harness {
    let state = AppState::new();
    state.start_interactive_demo();
    state.edit_settings(|p| {
        p.motion = Motion::Fps30;
        p.theme = ThemeChoice::Light;
    });
    state.show_performance(taskmanager_core::SeriesId::CpuTotal);
    let mut h = Harness::with_state(state);
    h.size = Size::new(1100., 700.);
    h.frame();
    h.click("cpu-overall");
    clock::advance(Duration::from_secs(1));
    h.frame();
    h
}

fn pixels(h: &mut Harness, id: &str) -> Vec<u8> {
    let r = h.rect(id);
    let mut fb = Framebuffer::new(h.size.width as u32, h.size.height as u32);
    h.app.paint(&mut GfxCtx::new(&mut fb));
    fb.pixels_flipped()
        .chunks_exact(h.size.width as usize * 4)
        .skip((h.size.height - r.y - r.height) as usize)
        .take(r.height as usize)
        .flat_map(|row| {
            row[r.x as usize * 4..(r.x + r.width) as usize * 4]
                .iter()
                .copied()
        })
        .collect()
}

#[test]
fn device_scroll_keeps_its_frame_and_changes_cadence_across_appearance_edits() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    h.state
        .show_performance(taskmanager_core::SeriesId::Sensor("system/fan-0".into()));
    h.frame();
    clock::advance(Duration::from_millis(100));
    h.frame();
    let positions = |h: &Harness| [h.rect("device-marker").y, h.rect("device-thermals").y];
    let before = positions(&h);
    let title = pixels(&mut h, "performance-title");
    h.state.set_theme(ThemeChoice::Dark);
    h.frame();
    assert_eq!(positions(&h), before);
    h.state.edit_settings(|p| {
        p.theme = ThemeChoice::Light;
        p.motion = Motion::Fps120;
    });
    h.frame();
    assert!(
        pixels(&mut h, "performance-title") == title,
        "device reveal jumped"
    );
    clock::advance(Duration::from_millis(9));
    h.frame();
    let after = positions(&h);
    assert!(
        after[0] < before[0] && after[1] > before[1],
        "{before:?} {after:?}"
    );
    assert!(
        pixels(&mut h, "performance-title") != title,
        "device reveal stuck at 30 fps"
    );
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    let stopped = positions(&h);
    let finished = pixels(&mut h, "performance-title");
    h.state.edit_settings(|p| p.motion = Motion::Fps60);
    h.frame();
    assert_eq!(positions(&h), stopped);
    assert!(
        pixels(&mut h, "performance-title") == finished,
        "finished fade resumed"
    );
}

#[test]
fn cpu_tabs_and_settings_preview_retime_together_without_restarting() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (page, marker, button) in [
        (Page::Performance, "cpu-view-marker", "cpu-mode"),
        (Page::Settings, "preview-marker", "preview-network"),
    ] {
        let mut h = switching();
        if page == Page::Settings {
            h.state.set_page(page);
            h.frame();
            h.click("jump-graphs");
            clock::advance(Duration::from_secs(1));
            h.frame();
        }
        h.click(button);
        clock::advance(Duration::from_millis(100));
        h.frame();
        let before = h.rect(marker);
        let plot = (page == Page::Performance).then(|| pixels(&mut h, "cpu-probe-age"));
        h.state.edit_settings(|p| p.motion = Motion::Fps120);
        h.frame();
        assert_eq!(h.rect(marker), before, "{page:?}");
        if let Some(ref image) = plot {
            assert!(*image == pixels(&mut h, "cpu-probe-age"), "plot jumped");
        }
        clock::advance(Duration::from_millis(9));
        h.frame();
        assert!(h.rect(marker).x > before.x, "{page:?} still at 30 fps");
        if let Some(image) = plot {
            assert!(
                image != pixels(&mut h, "cpu-probe-age"),
                "plot still at 30 fps"
            );
        }
        let current = h.rect(marker);
        h.state.set_theme(ThemeChoice::Dark);
        h.frame();
        assert_eq!(
            h.rect(marker),
            current,
            "{page:?} snapped after theme change"
        );
        h.state.edit_settings(|p| p.motion = Motion::Fps30);
        h.frame();
        let slower = h.rect(marker);
        assert!(slower.x >= current.x);
        clock::advance(Duration::from_millis(25));
        h.frame();
        assert_eq!(h.rect(marker), slower, "{page:?} ignored slower cadence");
        clock::advance(Duration::from_millis(76));
        h.frame();
        let center = |id: &str| {
            let r = h.rect(id);
            r.x + r.width / 2.
        };
        assert!((center(marker) - center(button)).abs() < 1.);
    }
}

#[test]
fn both_scroll_positions_survive_settings_only_for_this_performance_visit() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    h.size = Size::new(800., 600.);
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    let positions = |h: &Harness| [h.rect("device-cpu").y, h.rect("stat-Virtualization").y];
    let top = positions(&h);
    let cpu = h.rect("device-cpu");
    h.app.on_mouse_wheel(cpu.x + 30., 200., -2400.);
    h.app.on_mouse_wheel(640., 400., -2400.);
    clock::advance(Duration::from_millis(500));
    h.frame();
    let scrolled = positions(&h);
    assert!(
        scrolled[0] > top[0] && scrolled[1] > top[1],
        "{scrolled:?} {top:?}"
    );
    h.state.set_page(Page::Settings);
    h.frame();
    h.state.set_theme(ThemeChoice::Dark);
    h.state.set_page(Page::Performance);
    h.frame();
    assert_eq!(positions(&h), scrolled);
    h.state.set_page(Page::Summary);
    h.frame();
    h.state.set_page(Page::Performance);
    h.frame();
    assert_eq!(positions(&h), top);
}

#[test]
fn category_fade_and_marker_keep_their_frame_through_reload_and_theme() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    h.state.set_page(Page::SystemInfo);
    h.frame();
    clock::advance(Duration::from_secs(1));
    h.frame();
    h.click("category-5");
    clock::advance(Duration::from_millis(100));
    h.frame();
    let before = h.rect("category-marker");
    let title = pixels(&mut h, "category-title");
    h.state.set_theme(ThemeChoice::Dark);
    h.frame();
    assert_eq!(h.rect("category-marker"), before);
    h.state.edit_settings(|s| {
        s.theme = ThemeChoice::Light;
        s.motion = Motion::Fps120;
    });
    h.frame();
    h.click("machine-reload");
    assert!(
        pixels(&mut h, "category-title") == title,
        "category fade skipped ahead"
    );
    clock::advance(Duration::from_millis(9));
    h.frame();
    assert!(h.rect("category-marker").y < before.y);
    assert!(
        pixels(&mut h, "category-title") != title,
        "category fade stuck at 30 fps"
    );
    h.state.edit_settings(|s| s.motion = Motion::Off);
    h.frame();
    let end = pixels(&mut h, "category-title");
    h.state.edit_settings(|s| s.motion = Motion::Fps60);
    h.frame();
    assert!(pixels(&mut h, "category-title") == end);
}

#[test]
fn benchmark_slide_survives_theme_and_language_switches() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    h.state.set_page(Page::Benchmarks);
    h.frame();
    h.click("bench-mode-2");
    clock::advance(Duration::from_millis(100));
    h.frame();
    let mid = h.rect("bench-marker");
    h.state.edit_settings(|s| {
        s.theme = ThemeChoice::Dark;
        s.language = taskmanager_core::language::Language::Spanish;
    });
    h.frame();
    assert_eq!(h.rect("bench-marker"), mid);
    clock::advance(Duration::from_millis(110));
    h.frame();
    let center = |id: &str| {
        let r = h.rect(id);
        r.y + r.height / 2.
    };
    assert!((center("bench-marker") - center("bench-mode-2")).abs() < 1.);
}

#[test]
fn benchmark_dials_reveal_without_dimming_controls_or_restarting_on_rapid_clicks() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    h.state.set_page(Page::Benchmarks);
    h.frame();
    clock::advance(Duration::from_secs(1));
    h.frame();
    h.click("bench-mode-1");
    let start = pixels(&mut h, "bench-dials");
    let status = pixels(&mut h, "bench-status");
    clock::advance(Duration::from_millis(100));
    h.frame();
    let mid = pixels(&mut h, "bench-dials");
    assert!(mid != start, "gauges switched instantly");
    assert!(status == pixels(&mut h, "bench-status"));
    h.click("bench-mode-0");
    h.click("bench-mode-1");
    assert!(
        mid == pixels(&mut h, "bench-dials"),
        "quick switch restarted reveal"
    );
    h.state.edit_settings(|p| p.motion = Motion::Off);
    h.frame();
    let end = pixels(&mut h, "bench-dials");
    assert!(mid != end && status == pixels(&mut h, "bench-status"));
    h.state.edit_settings(|p| p.motion = Motion::Fps120);
    h.frame();
    assert!(end == pixels(&mut h, "bench-dials"));
}

#[test]
fn delayed_tab_layout_finishes_the_marker_and_plot_on_the_input_clock() {
    use taskmanager_core::SeriesId;
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (device, button, marker, plot) in [
        (
            None,
            "preview-network",
            "preview-marker",
            "settings-receive",
        ),
        (
            Some(SeriesId::CpuTotal),
            "cpu-mode",
            "cpu-view-marker",
            "cpu-probe-age",
        ),
        (
            Some(SeriesId::DiskRead("disk0".into())),
            "transfer-sizes",
            "transfer-view-marker",
            "disk-size-plot",
        ),
        (
            Some(SeriesId::NetRx("en0".into())),
            "transfer-sizes",
            "transfer-view-marker",
            "packet-size-plot",
        ),
    ] {
        let mut h = switching();
        if let Some(device) = device {
            h.state.show_performance(device);
            h.frame();
        } else {
            h.state.set_page(Page::Settings);
            h.frame();
            h.click("jump-graphs");
        }
        clock::advance(Duration::from_secs(1));
        h.frame();
        h.click_before_frame(button);
        clock::advance(Duration::from_millis(230));
        h.frame();
        let center = |id| {
            let r = h.rect(id);
            r.x + r.width / 2.
        };
        assert!(
            (center(marker) - center(button)).abs() < 1.,
            "{marker} still moving"
        );
        let settled = pixels(&mut h, plot);
        clock::advance(Duration::from_millis(250));
        h.frame();
        assert!(settled == pixels(&mut h, plot), "{plot} still fading");
    }
}

#[test]
fn two_cpu_tab_clicks_before_redraw_toggle_back_to_overall() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    let initial = h.rect("cpu-view-marker");
    h.click_before_frame("cpu-mode");
    h.click_before_frame("cpu-mode");
    h.frame();
    clock::advance(Duration::from_millis(250));
    h.frame();
    assert_eq!(h.rect("cpu-view-marker"), initial);
}

#[test]
fn delayed_list_layout_finishes_the_marker_and_details_on_the_input_clock() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    for (page, button, marker, detail) in [
        (
            Page::Performance,
            "device-memory",
            "device-marker",
            "performance-title",
        ),
        (
            Page::SystemInfo,
            "category-5",
            "category-marker",
            "category-title",
        ),
        (
            Page::Benchmarks,
            "bench-mode-2",
            "bench-marker",
            "bench-dials",
        ),
    ] {
        let mut h = switching();
        h.state.set_page(page);
        h.frame();
        clock::advance(Duration::from_secs(1));
        h.frame();
        h.click_before_frame(button);
        clock::advance(Duration::from_millis(220));
        h.frame();
        let center = |id| {
            let r = h.rect(id);
            r.y + r.height / 2.
        };
        assert!(
            (center(marker) - center(button)).abs() < 1.,
            "{marker} still moving"
        );
        let settled = pixels(&mut h, detail);
        clock::advance(Duration::from_millis(250));
        h.frame();
        assert!(settled == pixels(&mut h, detail), "{detail} still fading");
    }
}

#[test]
fn rapid_device_switches_share_the_detail_reveal_until_its_deadline() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let mut h = switching();
    h.click("device-memory");
    clock::advance(Duration::from_millis(100));
    h.frame();
    let mid = pixels(&mut h, "performance-title");
    h.click("device-cpu");
    h.click("device-memory");
    assert!(
        mid == pixels(&mut h, "performance-title"),
        "detail dimmed again"
    );
    clock::advance(Duration::from_millis(110));
    h.frame();
    let end = pixels(&mut h, "performance-title");
    assert!(mid != end);
    clock::advance(Duration::from_millis(200));
    h.frame();
    assert!(end == pixels(&mut h, "performance-title"));
}

#[test]
fn long_device_jump_matches_the_same_frame_after_a_layout_stall() {
    ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let _clock = clock::scoped_virtual(None);
    let sample = |late: bool, motion| {
        let mut h = switching();
        h.size = Size::new(800., 600.);
        h.state.edit_settings(|s| s.motion = motion);
        h.frame();
        h.state
            .show_performance(taskmanager_core::SeriesId::Sensor("system/fan-0".into()));
        if !late {
            h.frame();
        }
        clock::advance(Duration::from_millis(100));
        h.frame();
        (
            h.rect("device-marker"),
            h.rect("device-thermals"),
            pixels(&mut h, "performance-title"),
        )
    };
    for motion in [Motion::Fps30, Motion::Fps60, Motion::Fps120] {
        let normal = sample(false, motion);
        let delayed = sample(true, motion);
        assert_eq!(normal.0, delayed.0);
        assert_eq!(normal.1, delayed.1);
        assert!(normal.2 == delayed.2);
    }
}
