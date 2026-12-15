//! Startup changes use the selected definition, never a filtered row number.
use super::*;
use crate::platform::inventory::StartupChange;
use agg_gui::{CellInfo, DrawCtx};

#[derive(Default)]
pub(super) struct Control {
    pub confirm: Cell<bool>,
    pub applying: Cell<bool>,
}

// Windows registry locations are shared. Only Task Scheduler supplies a
// unique definition and a verified state for the switch in this column.
fn source(report: &Report, i: usize) -> Option<StartupSource> {
    report.startup_sources.as_ref()?.get(i).copied()
}
/// Translate the folder scope without changing paths, task IDs or Registry keys.
pub(super) fn location(report: &Report, i: usize, language: Language) -> &str {
    let path = &report.rows[i][3];
    if source(report, i) == Some(StartupSource::Folder) {
        let name = path.trim();
        if name.eq_ignore_ascii_case("Common Startup") {
            return language.text("Shared Startup folder");
        }
        if name.eq_ignore_ascii_case("Startup") || name.eq_ignore_ascii_case("User Startup") {
            return language.text("User Startup folder");
        }
    }
    path
}

// Keep real account names verbatim, even when they match a translated UI label.
pub(super) fn account(report: &Report, i: usize, language: Language) -> &str {
    let [_, owner, _, path] = &report.rows[i];
    if report.startup_sources.is_none() {
        return language.text(owner);
    }
    if owner != "—" {
        return owner;
    }
    let shared = match source(report, i) {
        Some(StartupSource::Folder) => path.trim().eq_ignore_ascii_case("Common Startup"),
        Some(StartupSource::Registry) => path.trim().split_once('\\').is_some_and(|(root, _)| {
            root.eq_ignore_ascii_case("HKLM") || root.eq_ignore_ascii_case("HKEY_LOCAL_MACHINE")
        }),
        _ => false,
    };
    if shared {
        language.text("Shared")
    } else {
        owner
    }
}

pub(super) fn has_state(report: &Report, i: usize) -> bool {
    report.startup_sources.is_none() || source(report, i) == Some(StartupSource::LogonTask)
}
#[derive(Clone, Copy)]
enum Registration {
    Batch,
    Once,
    Policy,
}

fn registration(report: &Report, i: usize) -> Option<Registration> {
    if source(report, i) == Some(StartupSource::Folder) {
        // Only identify a direct file. A shortcut can resolve to a batch
        // command, and an executable's final argument may be a script.
        let [name, _, command, _] = &report.rows[i];
        let (_, extension) = name.rsplit_once('.')?;
        let file = command.trim_matches('"').rsplit('\\').next()?;
        return (file.eq_ignore_ascii_case(name)
            && (extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")))
        .then_some(Registration::Batch);
    }
    if source(report, i) != Some(StartupSource::Registry) {
        return None;
    }
    let path = report.rows[i][3].trim();
    let ends_with = |suffix: &str| {
        path.get(path.len().saturating_sub(suffix.len())..)
            .is_some_and(|end| end.eq_ignore_ascii_case(suffix))
    };
    if ends_with(r"\RunOnce") {
        Some(Registration::Once)
    } else if ends_with(r"\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run") {
        Some(Registration::Policy)
    } else {
        None
    }
}

pub(super) fn search(report: &Report, i: usize, language: Language, query: &str) -> bool {
    let matches = |label| language.text(label).to_lowercase().contains(query);
    matches(status(report, i)) || source(report, i).is_some_and(|s| matches(s.label()))
}

pub(super) fn status(report: &Report, i: usize) -> &'static str {
    match registration(report, i) {
        Some(Registration::Batch) => return "Batch file",
        Some(Registration::Once) => return "Run once",
        Some(Registration::Policy) => return "Policy",
        None => {}
    }
    if !has_state(report, i) {
        return source(report, i).map_or("Unavailable", StartupSource::label);
    }
    match report.startup.get(&report.rows[i][3]) {
        Some(s) if s.enabled => "Enabled",
        Some(_) => "Disabled",
        None => "Unavailable",
    }
}

pub(super) fn editable(b: &Browser, d: &Listing) -> bool {
    !d.stale
        && !b.state.replaying()
        && b.pending.borrow().is_none()
        && d.selected
            .filter(|&i| has_state(&d.report, i))
            .and_then(|i| d.report.startup.get(&d.report.rows[i][3]))
            .is_some_and(|s| s.editable)
}

fn apply(b: &Browser) {
    let Some(service) = b.state.services() else {
        return;
    };
    let mut d = b.data.borrow_mut();
    if !b.startup.confirm.replace(false) || !editable(b, &d) {
        return;
    }
    let Some(i) = d.selected else { return };
    let row = d.report.rows[i].clone();
    let item = d.report.startup[&row[3]];
    let (send, recv) = mpsc::channel();
    b.host.result.set(None);
    b.startup.applying.set(true);
    b.pending.replace(Some(recv));
    d.report.note = "Updating startup settings…".into();
    drop(d);
    service.change_startup(
        StartupChange {
            row,
            enabled: !item.enabled,
            revision: item.revision,
        },
        send,
    );
    b.change();
}

pub(super) fn finish(b: &Browser, result: Result<Report, String>) {
    let mut d = b.data.borrow_mut();
    match result {
        Err(error) => d.report.note = error,
        Ok(report) => {
            b.state.capture_report(Request::Startup, &report);
            let selected = d.selected.map(|i| &d.report.rows[i][3]);
            d.selected = report.rows.iter().position(|r| Some(&r[3]) == selected);
            d.report = report;
            d.filter(Request::Startup, b.state.settings().language);
        }
    }
    b.change();
}

pub(super) fn details(b: &Rc<Browser>, f: &Fonts) -> View {
    let d = b.data.borrow();
    let v = current_visuals();
    let caption = crate::theme::caption_color(&v);
    let line = |s: &str, size, dim| {
        label(f, s, size)
            .with_color(if dim { caption } else { v.text_color })
            .with_h_anchor(HAnchor::STRETCH)
            .with_ellipsis_if_clipped(true)
            .with_tooltip(s)
    };
    let reviewing_task = b.startup.confirm.get()
        && d.selected
            .is_some_and(|i| source(&d.report, i) == Some(StartupSource::LogonTask));
    let package = d
        .selected
        .is_some_and(|i| source(&d.report, i) == Some(StartupSource::PackagedApp));
    let kind = d.selected.and_then(|i| registration(&d.report, i));
    let note = f.tr(if reviewing_task {
        "Changes future sign-in for this account. Running apps stay open."
    } else {
        host::notice(b).unwrap_or(
            if (package || kind.is_some())
                && !d.stale
                && !b.state.replaying()
                && b.pending.borrow().is_none()
                && matches!(
                    d.report.note.as_str(),
                    "" | "Manage startup switches in Windows Settings."
                        | "Manage logon tasks here and other entries in Windows Settings."
                )
            {
                match kind {
                    Some(Registration::Batch) => {
                        "Batch file in the Startup folder. Its enabled state is unknown."
                    }
                    Some(Registration::Once) => "Registered to run once at sign-in.",
                    Some(Registration::Policy) => "Windows policy lists this program for sign-in.",
                    None => "Startup declared by this app. Check its status in Windows Settings.",
                }
            } else {
                &d.report.note
            },
        )
    });
    let mut body = column()
        .with_gap(6.)
        .add(Box::new(line(note, 13., true).with_name("inventory-note")));
    let Some(i) = d.selected else {
        b.selection.forget_details();
        let prompt = if d.visible.is_empty() {
            "No entries to display"
        } else {
            "Select a row to see details"
        };
        return card(body.add(Box::new(line(f.tr(prompt), 15., false))));
    };
    let r = &d.report.rows[i];
    let mut actions: Vec<View> = Vec::new();
    let account = account(&d.report, i, f.language);
    let mut title = format!("{}   ·   {}", r[0], account);
    if editable(b, &d) {
        let enabled = d.report.startup[&r[3]].enabled;
        let action = if enabled { "Disable" } else { "Enable" };
        if b.startup.confirm.get() {
            title = format!("{} {}?   ·   {}", f.tr(action), r[0], account);
            let cancel = b.clone();
            let apply_to = b.clone();
            actions.push(Box::new(
                Button::new(f.tr("Cancel"), f.ui.clone())
                    .with_ghost()
                    .with_cancel_action()
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("startup-cancel")
                    .on_click(move || {
                        cancel.startup.confirm.set(false);
                        cancel.change();
                    }),
            ));
            actions.push(Box::new(
                Button::new(f.tr(action), f.ui.clone())
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("startup-apply")
                    .on_click(move || apply(&apply_to)),
            ));
        } else {
            let ask = b.clone();
            actions.push(Box::new(
                Button::new(f.tr(action), f.ui.clone())
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("startup-toggle")
                    .on_click(move || {
                        ask.startup.confirm.set(true);
                        ask.change();
                    }),
            ));
        }
    }
    // Windows entries can share a registry location but differ by account or command.
    let reveal = split::detail_lines(b, r.join("\0"), b.startup.confirm.get());
    let mut bar = row().with_v_anchor(VAnchor::STRETCH).add_flex(
        reveal(
            line(&title, 16., false)
                .with_v_anchor(VAnchor::CENTER)
                .with_name("startup-selection"),
        ),
        1.,
    );
    if actions.is_empty() && b.pending.borrow().is_none() {
        bar = bar.add(Box::new(
            label(f, f.tr("Read only"), 13.)
                .with_color(caption)
                .with_name("startup-read-only"),
        ));
    }
    for action in actions {
        bar = bar.add(action);
    }
    body = body.add(fixed(33., Box::new(bar))).add(reveal(
        line(
            &format!("{}   ·   {}", r[2], location(&d.report, i, f.language)),
            13.,
            true,
        )
        .with_name("startup-detail"),
    ));
    card(body)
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
    let path = &d.report.rows[i][3];
    let v = cell.visuals;
    let text = language.text(status(&d.report, i));
    if !has_state(&d.report, i) {
        use crate::fonts::fa;
        let (glyph, channel) = match (registration(&d.report, i), source(&d.report, i)) {
            (Some(Registration::Batch), _) => (fa::CODE, Channel::Energy),
            (Some(Registration::Once), _) => (fa::CLOCK_O, Channel::Cpu),
            (Some(Registration::Policy), _) => (fa::SHIELD, Channel::Gpu),
            (_, Some(StartupSource::Registry)) => (fa::CUBES, Channel::Cpu),
            (_, Some(StartupSource::PackagedApp)) => (fa::CUBE, Channel::Thermals),
            (_, Some(StartupSource::Folder)) => (fa::FOLDER_OPEN, Channel::Energy),
            _ => (fa::FILES_O, Channel::Memory),
        };
        draw_text(
            ctx,
            rect,
            &glyph.to_string(),
            false,
            b.reveal.ink(cell.row, ink(channel)),
        );
        rect.x += 21.;
        rect.width -= 21.;
        return draw_text(ctx, rect, text, false, b.reveal.ink(cell.row, v.text_color));
    }
    let Some(item) = d.report.startup.get(path) else {
        return draw_text(ctx, rect, text, false, v.text_dim);
    };
    if !d.stale && item.editable && !b.state.replaying() {
        let t = b.switches.position(i, item.enabled, &b.schedule.paint);
        super::paint_switch(ctx, &mut rect, t, v);
    }
    draw_text(
        ctx,
        rect,
        text,
        false,
        if item.enabled {
            ink(Channel::Cpu)
        } else {
            v.text_dim
        },
    );
}

pub(super) fn options(b: &Browser) -> Vec<&'static str> {
    let mut options = vec!["All entries"];
    if b.data.borrow().report.startup_sources.is_some() {
        options.extend(StartupSource::ALL.map(StartupSource::label));
    } else {
        options.extend(["Enabled", "Disabled", "Unavailable"]);
        if !b.state.replaying() {
            options.push("Editable");
        }
    }
    options
}
