//! Exercise real navigation targets, including the separate Settings footer.
use agg_gui::{widget::find_widget_screen_rect, App, Modifiers, MouseButton};
use taskmanager_core::{
    ui::chrome::{nav_row_id, SETTINGS_BUTTON_ID},
    AppState, Page,
};

pub(super) fn click(
    app: &mut App,
    state: &AppState,
    scene: &str,
    tick: usize,
) -> Result<(), String> {
    let page = match scene {
        "pages" => Page::ALL[tick],
        "nav-settings" => [Page::Settings, Page::Recorder][tick % 2],
        _ => [Page::Performance, Page::Recorder][tick % 2],
    };
    let id = if page == Page::Settings {
        SETTINGS_BUTTON_ID.to_owned()
    } else {
        nav_row_id(page.id())
    };
    press(app, &id)?;
    if state.page() != page {
        return Err(format!("{id} opened {:?}", state.page()));
    }
    Ok(())
}

pub(super) fn report(page: Page, times: &[f64]) {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    println!(
        "{page:?} · first {:.2} ms · p95 {:.2} ms",
        times[0],
        sorted[sorted.len() * 95 / 100]
    );
}

pub(super) fn press(app: &mut App, id: &str) -> Result<(), String> {
    let r = find_widget_screen_rect(app.root(), id).ok_or_else(|| format!("Missing {id}"))?;
    let (x, y) = (r.x + r.width * 0.5, 700. - r.y - r.height * 0.5);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_move(0., 0.);
    Ok(())
}

pub(super) fn reverse(app: &mut App, scene: &str, tick: usize, frame: u32) -> Result<(), String> {
    if scene == "packaged" && frame == 12 {
        super::inventory::select(app, tick % 2).map_err(|e| e.to_string())?;
    }
    // After two full trips, reverse the third jump during acceleration.
    if tick == 2 && frame == 6 {
        match scene {
            "settings" => press(app, "jump-appearance")?,
            "disk-list" => press(app, "disk-expand")?,
            _ => {}
        }
    }
    Ok(())
}

/// Open the ranking, switch its counter twice and return to the initial card.
pub(super) fn ranking_button(wakeups: bool, tick: usize) -> &'static str {
    match (wakeups, tick % 4) {
        (true, 1 | 2) => "energy-idle",
        (true, _) => "energy-switch",
        (false, 1 | 2) => "rank-subset",
        (false, _) => "rank-switch",
    }
}
