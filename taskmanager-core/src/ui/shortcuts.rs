//! Desktop commands run after the focused control and any modal sheet.
//! The browser keeps its own Find, bookmarks and preferences shortcuts.
use crate::{AppState, Fonts, Page};
use agg_gui::{focus, platform, EventResult, HAnchor, Key, Modifiers, TextField, Widget};

const FILTER: focus::FocusId = 0x4649_4e44;

pub(super) fn filter(state: &AppState, fonts: &Fonts, hint: &str) -> TextField {
    let hint = fonts.tr(hint);
    TextField::new(fonts.ui.clone())
        .with_font_size(14.)
        .with_h_anchor(HAnchor::STRETCH)
        .with_placeholder(hint)
        .with_focus_id(FILTER)
        .with_text_cell(state.browse().search.clone())
        .with_tooltip(super::chrome::shortcut_hint(state, hint, "F"))
}

// A repeated Find should select the query even when focus hasn't changed.
// Leave ordinary mouse clicks free to position the caret.
fn select_filter(widget: &mut dyn Widget) -> bool {
    if !widget.is_visible() {
        return false;
    }
    if widget.focus_id() == Some(FILTER) {
        if let Some(field) = widget
            .as_any_mut()
            .and_then(|w| w.downcast_mut::<TextField>())
        {
            field.select_all();
            focus::request_focus(FILTER);
            return true;
        }
    }
    widget
        .children_mut()
        .iter_mut()
        .any(|child| select_filter(child.as_mut()))
}

pub(super) fn handle(
    state: &AppState,
    page: &mut dyn Widget,
    key: &Key,
    mods: Modifiers,
) -> EventResult {
    if !state.is_desktop()
        || !platform::command_modifier_pressed(mods)
        || mods.ctrl == mods.meta
        || mods.shift
        || mods.alt
    {
        return EventResult::Ignored;
    }
    match key {
        Key::Char(',') => {
            if !state.settings_window().get() && state.page() != Page::Settings {
                focus::request_blur();
                state.show_settings();
            }
        }
        Key::Char('b' | 'B') => state.toggle_sidebar(),
        Key::Char('f' | 'F') if !state.settings_window().get() && select_filter(page) => {}
        _ => return EventResult::Ignored,
    }
    EventResult::Consumed
}
