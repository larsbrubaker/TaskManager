//! Service controls are available only for verified live jobs. A menu choice
//! opens the same confirmation as the switch and details buttons.
use super::*;
use crate::platform::inventory::{same_service, Row, ServiceAction as Action, ServiceChange};
use agg_gui::{
    CellInfo, DrawCtx, Event, MenuItem, MenuResponse, MouseButton, Point, PopupMenu, Rect, Size,
};

#[derive(Default)]
pub(super) struct Control {
    pub offset: Rc<Cell<f64>>,
    pub pending: Cell<bool>,
    pub confirm: Cell<Option<Action>>,
}

pub(super) fn actions(b: &Browser, d: &Listing, i: usize) -> &'static [Action] {
    if d.stale
        || b.state.replaying()
        || b.pending.borrow().is_some()
        || d.report.services.get(i).and_then(|s| s.revision).is_none()
    {
        return &[];
    }
    Action::available(&d.report.rows[i][1])
}

pub(super) fn description(report: &Report, i: usize, language: Language) -> &str {
    let desc = report
        .services
        .get(i)
        .map(|s| s.description.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    if report.note.ends_with("Simulated inventory") {
        language.text(desc)
    } else {
        desc
    }
}

fn apply(b: &Browser) {
    let Some(provider) = b.state.services() else {
        return;
    };
    let mut d = b.data.borrow_mut();
    let (Some(i), Some(action)) = (d.selected, b.jobs.confirm.take()) else {
        return;
    };
    if !actions(b, &d, i).contains(&action) {
        return;
    }
    let Some(revision) = d.report.services[i].revision else {
        return;
    };
    let row = d.report.rows[i].clone();
    let (send, recv) = mpsc::channel();
    b.jobs.pending.set(true);
    b.pending.replace(Some(recv));
    d.report.note = "Waiting for the service manager…".into();
    drop(d);
    provider.change_service(
        ServiceChange {
            row,
            action,
            revision,
        },
        send,
    );
    b.change();
}

/// A service is identified by its manager and name, independent of the
/// current PID. Ambiguous reports must not select a job on the user's behalf.
pub(super) fn unique(report: &Report, job: &Row) -> Option<usize> {
    let mut matches = report
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| same_service(r, job));
    let (i, _) = matches.next()?;
    matches.next().is_none().then_some(i)
}

pub(super) fn finish(b: &Browser, result: Result<Report, String>) {
    let mut d = b.data.borrow_mut();
    match result {
        Err(message) => d.report.note = message,
        Ok(report) => {
            b.state.capture_report(Request::Services, &report);
            let selected = d.selected.map(|i| &d.report.rows[i]);
            d.selected = selected.and_then(|old| unique(&report, old));
            d.report = report;
            d.filter(Request::Services, b.state.settings().language);
        }
    }
    b.change();
}

pub(super) fn paint(
    b: &Browser,
    d: &Listing,
    i: usize,
    cell: &CellInfo<'_>,
    ctx: &mut dyn DrawCtx,
    language: Language,
) {
    let mut rect = cell.rect;
    let row = &d.report.rows[i];
    let running = row[1] == "Running";
    if !d.stale
        && !b.state.replaying()
        && d.report
            .services
            .get(i)
            .is_some_and(|s| s.revision.is_some())
        && !Action::available(&row[1]).is_empty()
    {
        let t = b.switches.position(i, running, &b.schedule.paint);
        paint_switch(ctx, &mut rect, t, cell.visuals);
    }
    draw_text(
        ctx,
        rect,
        language.text(&row[1]),
        false,
        if running {
            ink(Channel::Cpu)
        } else {
            cell.visuals.text_dim
        },
    );
}

pub(super) fn details(b: &Rc<Browser>, f: &Fonts) -> View {
    let d = b.data.borrow();
    let line = |s: &str, size, dim| {
        label(f, s, size)
            .with_dim(dim)
            .with_h_anchor(HAnchor::STRETCH)
            .with_tooltip(s)
            .with_ellipsis_if_clipped(true)
    };
    let mut body = column().with_gap(6.).add(Box::new(
        line(f.tr(&d.report.note), 13., true).with_name("inventory-note"),
    ));
    let Some(i) = d.selected else {
        b.selection.forget_details();
        let hint = if d.visible.is_empty() {
            "No entries to display"
        } else {
            "Select a row to see details"
        };
        return card(body.add(Box::new(line(f.tr(hint), 15., false))));
    };
    let r = &d.report.rows[i];
    let available = actions(b, &d, i);
    let confirm = b.jobs.confirm.get().filter(|a| available.contains(a));
    let title = if let Some(action) = confirm {
        format!("{} {}?", f.tr(action.label()), r[0])
    } else {
        format!("{}   ·   {}", r[0], f.tr(&r[1]))
    };
    let reveal = split::detail_lines(b, format!("{}\0{}", r[3], r[0]), confirm.is_some());
    let mut bar = row().with_v_anchor(VAnchor::STRETCH).add_flex(
        reveal(line(&title, 16., false).with_name("service-selection")),
        1.,
    );
    let button = |title: &str, id: &str| {
        Button::new(f.tr(title), f.ui.clone())
            .with_name(id)
            .with_v_anchor(VAnchor::CENTER)
    };
    if let Some(action) = confirm {
        let (cancel, yes) = (b.clone(), b.clone());
        bar = bar
            .add(Box::new(
                button("Cancel", "service-cancel")
                    .with_ghost()
                    .with_cancel_action()
                    .on_click(move || {
                        cancel.jobs.confirm.set(None);
                        cancel.change();
                    }),
            ))
            .add(Box::new(
                button(action.label(), "service-apply").on_click(move || apply(&yes)),
            ));
    } else {
        for &action in available {
            let ask = b.clone();
            let id = match action {
                Action::Start => "service-start",
                Action::Stop => "service-stop",
                Action::Restart => "service-restart",
            };
            bar = bar.add(Box::new(button(action.label(), id).on_click(move || {
                ask.jobs.confirm.set(Some(action));
                ask.change();
            })));
        }
    }
    if available.is_empty() && b.pending.borrow().is_none() {
        bar = bar.add(Box::new(label(f, f.tr("Read only"), 13.).with_dim(true)));
    }
    let detail = format!(
        "{}   ·   PID {}   ·   {}",
        r[3],
        r[2],
        description(&d.report, i, f.language)
    );
    body = body
        .add(fixed(33., Box::new(bar)))
        .add(reveal(line(&detail, 13., true).with_name("service-detail")));
    card(body)
}

// Table handles left clicks. This host adds right-click menus in the same
// scrolled coordinate space without rebuilding the table or its scroll view.
struct Host {
    bounds: Rect,
    children: Vec<View>,
    browser: Rc<Browser>,
    fonts: Fonts,
    menu: PopupMenu,
    closing: bool,
}
pub(super) fn with_menu(table: View, browser: Rc<Browser>, fonts: &Fonts) -> View {
    Box::new(Host {
        bounds: Rect::default(),
        children: vec![table],
        browser,
        fonts: fonts.clone(),
        menu: PopupMenu::new(vec![]),
        closing: false,
    })
}
impl Widget for Host {
    fn type_name(&self) -> &'static str {
        "ServiceTable"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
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
        self.children[0].layout(size);
        self.children[0].set_bounds(Rect::new(0., 0., size.width, size.height));
        size
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        self.menu.sync_root_origin(ctx);
    }
    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        self.menu.paint_local(
            ctx,
            self.fonts.ui.clone(),
            14.,
            agg_gui::widget::current_viewport(),
        );
    }
    fn hit_test_global_overlay(&self, _: Point) -> bool {
        self.menu.is_open() || self.closing
    }
    fn has_active_modal(&self) -> bool {
        self.menu.is_open() || self.closing
    }
    fn blocks_child_interaction(&self) -> bool {
        self.has_active_modal()
    }
    fn preview_event(&mut self, event: &Event) -> EventResult {
        if self.closing && matches!(event, Event::MouseUp { .. }) {
            return self.on_event(event);
        }
        EventResult::Ignored
    }
    fn keeps_focus_on_press(&self) -> bool {
        true
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        let b = &self.browser;
        // Menu actions fire on press, whereas the table selects on release.
        // Retain the overlay through that release to avoid selecting a row underneath.
        if self.closing {
            match event {
                Event::MouseUp { .. } => {
                    self.closing = false;
                    return EventResult::Consumed;
                }
                Event::MouseDown { .. } | Event::WindowDeactivated => self.closing = false,
                _ => return EventResult::Ignored,
            }
        }
        if self.menu.is_open() {
            let (result, response) = self
                .menu
                .handle_local_event(event, agg_gui::widget::current_viewport());
            self.closing = matches!(event, Event::MouseDown { .. }) && !self.menu.is_open();
            if let MenuResponse::Action(name) = response {
                let d = b.data.borrow();
                if let Some(i) = d.selected {
                    b.jobs.confirm.set(
                        actions(b, &d, i)
                            .iter()
                            .copied()
                            .find(|a| a.label() == name),
                    );
                    b.change();
                }
            }
            return result;
        }
        let Event::MouseDown {
            pos,
            button: MouseButton::Right,
            ..
        } = event
        else {
            return EventResult::Ignored;
        };
        let y = self.bounds.height - 35. - pos.y;
        if y < 0. {
            return EventResult::Ignored;
        }
        let index = ((y + b.jobs.offset.get()) / 31.).floor() as usize;
        let mut d = b.data.borrow_mut();
        let Some(&i) = d.visible.get(index) else {
            return EventResult::Ignored;
        };
        b.selection.select(b, &d, index);
        d.selected = Some(i);
        b.jobs.confirm.set(None);
        let choices = actions(b, &d, i);
        if !choices.is_empty() {
            self.menu.replace_items(
                choices
                    .iter()
                    .map(|a| MenuItem::action(self.fonts.tr(a.label()), a.label()).into())
                    .collect(),
            );
            self.menu.open_at_local(*pos);
        }
        b.change();
        EventResult::Consumed
    }
}
