//! Shared deterministic fixture for full-size page captures and reference review.
use agg_gui::{clock, ui_thread, Framebuffer, GfxCtx, Size};
use std::time::Duration;
use taskmanager_core::{
    build_app, install_theme_and_fonts, platform::demo::profile,
    ui::pages::performance::device_choices, AppState, Page, SeriesId as Id, ThemeChoice,
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const W: u32 = 2484;
pub const H: u32 = 1582;

fn device_name(id: &Id, key: &str) -> String {
    let suffix = match id {
        Id::CpuTotal => "1-cpu",
        Id::MemoryUsed => "2-memory",
        Id::GpuUtil(v) if v == profile::GPU_ID => "3-gpu",
        Id::NpuActive(v) if v == profile::NPU_ID => "4-npu",
        Id::DiskRead(v) if v == profile::DISK_ID => "5-disk",
        Id::NetRx(v) if v == profile::PRIMARY_NET => "6-network",
        Id::SystemPower => "7-energy",
        Id::Hotspot => "8-thermals",
        _ => key,
    };
    format!("02-performance-{}", suffix.replace(['/', '\\'], "-"))
}

pub fn render(
    themes: &[ThemeChoice],
    language: taskmanager_core::language::Language,
    mut emit: impl FnMut(ThemeChoice, &str, &[u8]) -> Result<()>,
) -> Result<()> {
    ui_thread::mark_current_thread_as_ui_thread();
    let _clock = clock::scoped_virtual(None);
    let fonts = install_theme_and_fonts(2.)?;
    let state = AppState::new();
    state.edit_settings(|s| s.language = language);
    state.start_demo();
    for _ in 0..60 {
        clock::advance(Duration::from_secs(1));
        ui_thread::invoke_pending_actions();
        state.tick_demo();
    }
    let mut views = vec![];
    for (i, page) in Page::ALL.into_iter().enumerate() {
        let name = match page {
            Page::Processor => "apple-silicon",
            Page::Recorder => "flight-recorder",
            Page::Settings => "settings-01",
            _ => page.id(),
        };
        views.push((format!("{:02}-{name}", i + 1), page, None));
        if page == Page::Performance {
            for (id, key) in device_choices(&state) {
                views.push((device_name(&id, &key), page, Some(id)));
            }
        }
    }
    for &theme in themes {
        state.set_theme(theme);
        for (name, page, id) in &views {
            if *page == Page::Performance {
                state.show_performance(id.clone().unwrap_or(Id::CpuTotal));
            } else {
                state.set_page(*page);
            }
            let mut app = build_app(&state, &fonts);
            let mut fb = Framebuffer::new(W, H);
            let size = Size::new(W.into(), H.into());
            app.layout(size);
            app.paint(&mut GfxCtx::new(&mut fb));
            clock::advance(Duration::from_millis(450));
            app.layout(size);
            app.paint(&mut GfxCtx::new(&mut fb));
            let pixels = fb.pixels_flipped();
            // Both top corners and the bottom status bar must be painted.
            for (x, y) in [(12, 12), (W - 12, 12), (W - 12, H - 12)] {
                if pixels[((y * W + x) * 4 + 3) as usize] == 0 {
                    return Err(format!("Unpainted edge on {name} at {x},{y}").into());
                }
            }
            emit(theme, name, &pixels)?;
        }
    }
    Ok(())
}
