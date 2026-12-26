//! Process commands shared by the details pane, keyboard and table popup.
//! The popup keeps the clicked identity while the live table reorders.
use super::*;
use crate::fonts::fa;
use agg_gui::{
    widget::current_viewport,
    widgets::menu::{MenuEntry, MenuItem, MenuResponse, PopupMenu},
    Event, Key, MouseButton, Point, Size,
};

pub(super) const ROW: f64 = 26.;
pub(super) const HEADER: f64 = 33.;
pub(super) const FOCUS: agg_gui::focus::FocusId = 0x5052_4f43;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Properties,
    Copy,
    Reveal,
    End,
    Force,
}

const ITEMS: [(Action, &str); 5] = [
    (Action::Properties, "menu-properties"),
    (Action::Copy, "menu-copy"),
    (Action::Reveal, "menu-reveal"),
    (Action::End, "menu-end"),
    (Action::Force, "menu-force"),
];
impl Action {
    pub(super) fn title(self, b: &Browser, p: &ProcessRow) -> Option<&'static str> {
        let path = p.exe.as_deref().is_some_and(|s| !s.is_empty());
        if self == Self::Properties {
            return Some("Properties");
        }
        if self == Self::Copy {
            return path.then_some("Copy path");
        }
        let services = b.state.services()?;
        if p.is_exited() || !b.latest.borrow().as_ref()?.process_count.is_value() {
            return None;
        }
        if self == Self::Reveal {
            return (path && services.supports_reveal()).then_some("Reveal executable");
        }
        if p.key.pid.0 <= 1 {
            return None;
        }
        if self == Self::Force {
            return Some("Force quit");
        }
        if !services.supports_graceful_exit() {
            return None;
        }
        if services.closes_window() {
            (p.kind == crate::process::ProcessKind::Application).then_some("Close window")
        } else {
            Some("End task")
        }
    }

    pub(super) fn invoke(self, b: &Browser, key: ProcessKey) {
        if b.state.selected_process() != Some(key) {
            return;
        }
        b.refresh();
        let latest = b.latest.borrow();
        let Some(row) = latest.as_ref().and_then(|s| s.processes.value()?.get(&key)) else {
            return;
        };
        if self.title(b, row).is_none() {
            return;
        }
        match self {
            Self::Properties => b.motion.properties.target(true, b.state.settings().motion),
            Self::End | Self::Force => {
                b.reset_actions();
                b.confirm.set(Some((key, self == Self::Force)));
            }
            Self::Copy => {
                let Some(path) = &row.exe else { return };
                agg_gui::clipboard::set_text(path);
                *b.message.borrow_mut() = "Path copied.".into();
            }
            Self::Reveal => {
                let (Some(service), Some(path)) = (b.state.services(), &row.exe) else {
                    return;
                };
                if b.reveal.borrow().is_some() {
                    return;
                }
                let (tx, rx) = std::sync::mpsc::channel();
                *b.reveal.borrow_mut() = Some(rx);
                *b.message.borrow_mut() = "Opening file manager…".into();
                service.reveal_executable(key, path.clone(), tx);
            }
        }
        b.change();
    }
}

pub(super) fn host(b: &Rc<Browser>, f: &Fonts, offset: Rc<Cell<f64>>, table: View) -> View {
    Box::new(Host {
        browser: b.clone(),
        fonts: f.clone(),
        offset,
        children: vec![table],
        bounds: Rect::default(),
        seen: Default::default(),
        open: None,
    })
}

struct Host {
    browser: Rc<Browser>,
    fonts: Fonts,
    offset: Rc<Cell<f64>>,
    children: Vec<View>,
    bounds: Rect,
    seen: keyboard::Seen,
    open: Option<(ProcessKey, PopupMenu)>,
}
impl Host {
    fn open_at(&mut self, pos: Point) {
        let y = self.bounds.height - HEADER - pos.y;
        if y < 0. || pos.y < 0. {
            return;
        }
        let index = ((y + self.offset.get()) / ROW).floor() as usize;
        let b = &self.browser;
        let Some(key) = b.rows.borrow().get(index).and_then(Entry::key) else {
            return;
        };
        let snapshot = b.latest.borrow();
        let Some(row) = snapshot
            .as_ref()
            .and_then(|s| s.processes.value()?.get(&key))
        else {
            return;
        };
        b.select(Some(key));
        let mut entries = Vec::new();
        let mut separated = false;
        for (action, id) in ITEMS {
            let Some(label) = action.title(b, row) else {
                continue;
            };
            let icon = match action {
                Action::Properties => fa::INFO_CIRCLE,
                Action::Copy => fa::FILES_O,
                Action::Reveal => fa::FOLDER_OPEN,
                Action::End => fa::STOP,
                Action::Force => fa::TIMES_CIRCLE,
            };
            let mut item = MenuItem::action(self.fonts.tr(label), id)
                .icon(icon)
                .with_automation_name(id);
            if action == Action::Properties {
                let name = row.name.chars().take(24).collect::<String>();
                item = item.description(format!("PID {} · {name}", key.pid));
            }
            if action == Action::End {
                item = item.shortcut(self.fonts.tr("Delete"));
            }
            if !separated && matches!(action, Action::End | Action::Force) {
                entries.push(MenuEntry::Separator);
                separated = true;
            }
            entries.push(item.into());
        }
        let mut popup = PopupMenu::new(entries);
        popup.open_at_local(pos);
        self.open = Some((key, popup));
    }
}
impl Widget for Host {
    fn type_name(&self) -> &'static str {
        "ProcessActions"
    }
    fn id(&self) -> Option<&str> {
        Some("process-actions")
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, r: Rect) {
        self.bounds = r;
    }
    fn children(&self) -> &[View] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<View> {
        &mut self.children
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn v_anchor(&self) -> VAnchor {
        VAnchor::STRETCH
    }
    fn layout(&mut self, size: Size) -> Size {
        self.browser
            .icons
            .borrow_mut()
            .poll(self.browser.state.settings().motion);
        let height = size.height - HEADER;
        self.browser
            .keep_in_view(&self.seen, self.offset.get(), height);
        let size = self.children[0].layout(size);
        self.seen = self.browser.seen(self.offset.get(), height);
        self.children[0].set_bounds(Rect::new(0., 0., size.width, size.height));
        if let Some((key, _)) = &self.open {
            let b = &self.browser;
            if b.state.selected_process() != Some(*key)
                || b.latest
                    .borrow()
                    .as_ref()
                    .and_then(|s| s.processes.value()?.get(key))
                    .is_none()
            {
                self.open = None;
            }
        }
        size
    }
    // The table has the focus. A click in the popup must leave it there.
    fn keeps_focus_on_press(&self) -> bool {
        self.has_active_modal()
    }
    fn has_active_modal(&self) -> bool {
        self.open.is_some()
    }
    // The table selects on release. Capture the press here while the menu
    // is open so its matching release cannot select the row underneath.
    fn claims_pointer_exclusively(&self, _: Point) -> bool {
        self.has_active_modal()
    }
    fn hit_test_global_overlay(&self, _: Point) -> bool {
        self.has_active_modal()
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        // Sample once so all columns and the arrow share a frame, even if
        // rasterizing a long table spans more than one refresh interval.
        let mut turn = self.browser.turn.borrow_mut();
        if let Some(active) = turn.as_mut() {
            active.progress = active.arrow.tick();
            if !active.arrow.is_animating() {
                *turn = None;
            }
        }
        if let Some((_, menu)) = &mut self.open {
            menu.sync_root_origin(ctx);
        }
    }
    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        if let Some((_, menu)) = &mut self.open {
            menu.paint_local(ctx, self.fonts.ui.clone(), 14., current_viewport());
        }
    }
    fn find_named_targets(&self, name: &str, out: &mut Vec<agg_gui::NamedTarget>) {
        if let Some((_, menu)) = &self.open {
            menu.named_row_targets(name, current_viewport(), out);
        }
    }
    fn preview_event(&mut self, event: &Event) -> EventResult {
        if self.open.is_some() {
            return self.on_event(event);
        }
        if let Event::MouseDown {
            pos,
            button: MouseButton::Right,
            ..
        } = event
        {
            self.open_at(*pos);
            return EventResult::Consumed;
        }
        EventResult::Ignored
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        if let Some((key, popup)) = &mut self.open {
            if matches!(event, Event::MouseUp { .. }) && popup.take_suppress_mouse_up() {
                return EventResult::Consumed;
            }
            let (_, response) = popup.handle_local_event(event, current_viewport());
            if let MenuResponse::Action(id) = response {
                let key = *key;
                self.open = None;
                if let Some((action, _)) = ITEMS.iter().find(|(_, name)| *name == id) {
                    action.invoke(&self.browser, key);
                }
            } else if !popup.is_open() {
                self.open = None;
            }
            return EventResult::Consumed;
        }
        let b = &self.browser;
        if let Event::KeyDown { key, modifiers } = event {
            if *modifiers != Default::default() {
                return EventResult::Ignored;
            }
            if matches!(key, Key::ArrowLeft | Key::ArrowRight) {
                return if b.disclose(*key == Key::ArrowRight) {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                };
            }
            if let Some(target) = b.state.selected_process() {
                match key {
                    Key::Delete if b.confirm.get().is_none() => Action::End.invoke(b, target),
                    Key::Escape if b.confirm.get().is_some() => b.select(Some(target)),
                    _ => return EventResult::Ignored,
                }
                return EventResult::Consumed;
            }
        }
        EventResult::Ignored
    }
}
