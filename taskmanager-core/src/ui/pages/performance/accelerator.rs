//! Divide spare space among the visible GPU and neural histories. A scroll
//! view measures at unlimited height, so use the logical window dimensions.
use super::*;
pub(super) const ENGINE_WIDTH: f64 = 238.;
pub(super) const OVERVIEW_WIDTH: f64 = 130.;

pub(super) fn width(state: &AppState) -> usize {
    // Device list, row gap, padding and vertical scrollbar.
    let sidebar = if state.sidebar_visible() {
        crate::ui::chrome::SIDEBAR_WIDTH
    } else {
        0.
    };
    (agg_gui::widget::current_viewport().width.round() - sidebar - 270.).max(1.) as usize
}

fn rows(count: usize, width: usize, minimum: f64, gap: f64) -> usize {
    let columns = ((width as f64 + gap) / (minimum + gap)).floor().max(1.) as usize;
    count.div_ceil(columns)
}

fn room(device: &Device, width: usize, header: f64) -> f64 {
    // Reserve one line of readings plus 70 points per additional
    // wrapped line. Narrow layouts retain their scrollable minima.
    let lines = rows(device.stats.len(), width, 121., 7.).max(1);
    agg_gui::widget::current_viewport().height.round() - header - 70. * lines as f64
}

pub(super) fn gpu(state: &AppState, device: &Device, plots: usize, engines: usize) -> (f64, f64) {
    let width = width(state);
    let overview_rows = rows(plots, width, OVERVIEW_WIDTH, 10.);
    let engine_rows = if width as f64 >= 2. * ENGINE_WIDTH + 10. {
        engines.div_ceil(2)
    } else {
        engines
    };
    let (overview, engine) = match engines {
        0 => (286., 0.),
        1 | 2 => (204., 128.),
        _ => (154., 100.),
    };
    let count = (overview_rows + engine_rows) as f64;
    let minimum =
        overview * overview_rows as f64 + engine * engine_rows as f64 + 10. * (count - 1.);
    let extra = ((room(device, width, 260.) - minimum) / count)
        .floor()
        .max(0.);
    (overview + extra, engine + extra)
}

pub(super) fn neural(state: &AppState, device: &Device) -> f64 {
    // The activity legend sits below the subtitle on a separate line.
    room(device, width(state), 290.)
}

/// Inventory only has a subtitle and a note. Reserve the power chart's
/// minimum height first, then split spare space with that chart when present.
pub(super) fn inventory(state: &AppState, device: &Device, cores: u32, power: bool) -> (f64, f64) {
    let width = width(state);
    let stats = rows(device.stats.len(), width, 121., 7.);
    let height = agg_gui::widget::current_viewport().height.round() - 260. - 70. * stats as f64;
    let count = f64::from(cores.div_ceil(4).max(1));
    let spare = (height - 16. - 50. * count - if power { 158. } else { 0. }).max(0.);
    // Keep the four columns legible in a narrow window and avoid very tall cells.
    let limit = (width as f64 * 0.19).clamp(50., 138.);
    let extra = if power { spare * 0.5 } else { spare };
    let pitch = (50. + extra / count).floor().min(limit);
    (pitch, 148. + spare - (pitch - 50.) * count)
}
