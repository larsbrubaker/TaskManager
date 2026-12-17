//! Startup changes use the selected definition, never a filtered row number.
mod command;
mod scope;
use super::*;
use crate::platform::inventory::StartupChange;
use agg_gui::{CellInfo, DrawCtx};
use scope::restriction;

#[derive(Default)]
pub(super) struct Control {
    pub confirm: Cell<bool>,
    pub applying: Cell<bool>,
    pub command: ranking::Switch,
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
    Web,
    ClickOnce,
    Shortcut,
    Executable,
    Batch,
    ScriptSettings,
    Script(&'static str),
    Once,
    Policy,
}

// Use Windows path syntax even when replaying a report on another OS.
// Match a single path, never a resolved target or a command's last argument.
fn direct_path<'a>(name: &str, command: &'a str) -> Option<&'a str> {
    let path = command.trim();
    let path = if let Some(rest) = path.strip_prefix('"') {
        rest.strip_suffix('"')?
    } else {
        // A bare program followed by a relative argument can otherwise
        // look like a directory with a space in its name. Keep ambiguous
        // commands under the general folder label.
        if let Some((parent, _)) = path.rsplit_once('\\') {
            if parent
                .split_inclusive(' ')
                .any(|word| word.strip_suffix(' ').and_then(file_kind).is_some())
            {
                return None;
            }
        }
        path
    };
    let tail = if let Some(unc) = path.strip_prefix(r"\\") {
        unc
    } else {
        let (drive, tail) = path.split_once(r":\")?;
        if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() {
            return None;
        }
        tail
    };
    if tail.chars().any(char::is_control)
        || tail.contains(['"', ':'])
        || !tail.rsplit('\\').next()?.eq_ignore_ascii_case(name)
    {
        return None;
    }
    Some(path)
}

fn file_kind(name: &str) -> Option<Registration> {
    let (_, ext) = name.rsplit_once('.')?;
    [
        ("url", Registration::Web),
        ("website", Registration::Web),
        ("appref-ms", Registration::ClickOnce),
        ("lnk", Registration::Shortcut),
        ("exe", Registration::Executable),
        ("com", Registration::Executable),
        ("bat", Registration::Batch),
        ("cmd", Registration::Batch),
        ("vbs", Registration::Script("VBScript")),
        ("js", Registration::Script("JScript")),
        ("wsf", Registration::Script("WSF")),
        ("vbe", Registration::Script("VBE")),
        ("jse", Registration::Script("JSE")),
        ("wsh", Registration::ScriptSettings),
    ]
    .into_iter()
    .find_map(|(suffix, kind)| ext.eq_ignore_ascii_case(suffix).then_some(kind))
}

// Login definitions often differ only at the end of a long bundle ID.
// Identify the file from the report so recordings work on other platforms.
fn definition_file(report: &Report, i: usize) -> bool {
    let path = &report.rows[i][3];
    report.startup_sources.is_none() && (path.ends_with(".plist") || path.ends_with(".desktop"))
}

/// Use the original row index. Validate the recorded basename as well so
/// mismatched metadata never turns an argument into a copyable path.
fn matched_file(report: &Report, i: usize) -> Option<&str> {
    if source(report, i) != Some(StartupSource::Folder) {
        return None;
    }
    let path = report.startup_files.get(&i)?;
    let name = path.rsplit('\\').next()?;
    let (stem, _) = name.rsplit_once('.')?;
    let title = report.rows[i][0].to_lowercase();
    if name.to_lowercase() != title && stem.to_lowercase() != title {
        return None;
    }
    file_kind(name)?;
    direct_path(name, path)
}

fn registration(report: &Report, i: usize) -> Option<Registration> {
    if source(report, i) == Some(StartupSource::Folder) {
        let [name, _, command, _] = &report.rows[i];
        if let Some(path) = matched_file(report, i) {
            return file_kind(path);
        }
        return direct_path(name, command).and_then(|_| file_kind(name));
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

// A scheduler name is unique only inside its folder. Sort by the same
// full path that the user sees, including when two tasks run one program.
pub(super) fn name(report: &Report, i: usize) -> &str {
    if source(report, i) == Some(StartupSource::LogonTask) {
        &report.rows[i][3]
    } else {
        &report.rows[i][0]
    }
}

pub(super) fn search(report: &Report, i: usize, language: Language, query: &str) -> bool {
    let matches = |label| language.text(label).to_lowercase().contains(query);
    matched_file(report, i).is_some_and(|path| path.to_lowercase().contains(query))
        || scope::extra(report, i)
            .iter()
            .any(|p| p.to_lowercase().contains(query))
        || (!scope::extra(report, i).is_empty() && matches("programs"))
        || matches(status(report, i))
        || restriction(report, i).is_some_and(|r| r.badge(language).to_lowercase().contains(query))
        || source(report, i).is_some_and(|s| matches(s.label()))
        || match registration(report, i) {
            Some(Registration::Script(format)) => {
                matches("Windows script")
                    || (format == "VBE" && matches("VBScript"))
                    || (format == "JSE" && matches("JScript"))
            }
            _ => false,
        }
}

pub(super) fn status(report: &Report, i: usize) -> &'static str {
    match registration(report, i) {
        Some(Registration::Web) => return "Web link",
        Some(Registration::ClickOnce) => return "ClickOnce",
        Some(Registration::Shortcut) => return "Shortcut",
        Some(Registration::Executable) => return "Executable",
        Some(Registration::Batch) => return "Batch file",
        Some(Registration::Script(format)) => return format,
        Some(Registration::ScriptSettings) => return "WSH settings",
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
            .filter(|&i| has_state(&d.report, i) && restriction(&d.report, i).is_none())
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

// Reject further edits until a fresh inventory arrives. Leave the Editable
// filter so the selected item and failure remain visible. On Windows the
// same slot is the logon task source, which still describes the saved rows.
pub(super) fn invalidate(b: &Browser) {
    b.update(|d| {
        d.stale = !d.report.rows.is_empty();
        if d.report.startup_sources.is_none() && d.filter == 4 {
            d.filter = 0;
        }
    });
}

pub(super) fn finish(b: &Browser, result: Result<Report, String>) {
    let mut d = b.data.borrow_mut();
    match result {
        Err(error) => {
            // A failed verification can follow a successful host write.
            // Keep the last confirmed values until a fresh inventory arrives.
            d.report.note = error;
            drop(d);
            return invalidate(b);
        }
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
    let scope = d.selected.and_then(|i| restriction(&d.report, i));
    let package = d
        .selected
        .is_some_and(|i| source(&d.report, i) == Some(StartupSource::PackagedApp));
    let kind = d.selected.and_then(|i| registration(&d.report, i));
    let note = f.tr(if reviewing_task {
        "Changes future sign-in for this account. Running apps stay open."
    } else {
        host::notice(b).unwrap_or(
            if (package || kind.is_some() || scope.is_some())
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
                    Some(Registration::Web) => {
                        "Web link in the Startup folder. Destination not opened."
                    }
                    Some(Registration::ClickOnce) => {
                        "ClickOnce shortcut in the Startup folder. Target not opened."
                    }
                    Some(Registration::Shortcut) => {
                        "Shortcut in the Startup folder. Target not opened."
                    }
                    Some(Registration::Executable) => {
                        "Executable in the Startup folder. Its enabled state is unknown."
                    }
                    Some(Registration::Batch) => {
                        "Batch file in the Startup folder. Its enabled state is unknown."
                    }
                    Some(Registration::ScriptSettings) => {
                        "Windows Script Host settings. Referenced script not opened."
                    }
                    Some(Registration::Script(_)) => {
                        "Windows script in the Startup folder. Its enabled state is unknown."
                    }
                    Some(Registration::Once) => "Registered to run once at sign-in.",
                    Some(Registration::Policy) => "Windows policy lists this program for sign-in.",
                    None => scope.map_or(
                        "Startup declared by this app. Check its status in Windows Settings.",
                        scope::Scope::note,
                    ),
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
    let matched = matched_file(&d.report, i);
    let name = matched
        .and_then(|path| path.rsplit('\\').next())
        .unwrap_or(&r[0]);
    let mut title = format!("{name}   ·   {account}");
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
    let file = if source(&d.report, i) == Some(StartupSource::Folder) {
        matched.or_else(|| direct_path(&r[0], &r[2]))
    } else {
        None
    };
    let mut heading = line(&title, 16., false)
        .with_v_anchor(VAnchor::CENTER)
        .with_name("startup-selection");
    let task = source(&d.report, i) == Some(StartupSource::LogonTask);
    if file.is_some() || task || package || definition_file(&d.report, i) {
        heading = heading.with_ellipsis_mode(agg_gui::EllipsisMode::PathMiddle);
    }
    let mut bar = row()
        .with_v_anchor(VAnchor::STRETCH)
        .add_flex(reveal(heading), 1.);
    let read_only = actions.is_empty() && b.pending.borrow().is_none();
    let copy_path = file.filter(|_| read_only && kind.is_some() && !b.state.replaying());
    let badge = || {
        let status = if d.stale {
            label(f, f.tr("Last known state"), 13.)
                .with_tooltip(f.tr("Refresh to check the current state."))
        } else if let Some(scope) = scope {
            label(f, scope.badge(f.language), 13.)
        } else {
            label(f, f.tr("Read only"), 13.)
        };
        Box::new(status.with_color(caption).with_name("startup-read-only"))
    };
    let alternate =
        matched.filter(|path| !path.eq_ignore_ascii_case(r[2].trim_matches('"')) && r[2] != "—");
    let command = b.startup.command.shown.get();
    if alternate.is_some() {
        use crate::ui::SecondaryButton as _;
        let owner = b.clone();
        let action = if command { "Show path" } else { "Show command" };
        bar = bar.add(Box::new(
            Button::new(f.tr(action), f.ui.clone())
                .secondary()
                // Keep the heading and pointer target still when the label changes.
                .with_min_size(agg_gui::Size::new(134., 0.))
                .with_v_anchor(VAnchor::CENTER)
                .with_name("startup-show-command")
                .on_click(move || {
                    owner.startup.command.toggle(owner.state.settings().motion);
                    owner.change();
                }),
        ));
    }
    if let Some(path) = copy_path {
        use crate::ui::SecondaryButton as _;
        let owner = b.clone();
        let path = path.to_owned();
        bar = bar.add(Box::new(
            Button::new(f.tr("Copy path"), f.ui.clone())
                .secondary()
                .with_v_anchor(VAnchor::CENTER)
                .with_name("startup-copy-path")
                .with_tooltip(&path)
                .on_click(move || {
                    agg_gui::clipboard::set_text(&path);
                    owner.host.result.set(Some(host::Outcome::Copied(i)));
                    owner.change();
                }),
        ));
    } else if read_only {
        bar = bar.add(badge());
    }
    for action in actions {
        bar = bar.add(action);
    }
    if task || package || definition_file(&d.report, i) {
        // Elide the program and definition independently. Treating both
        // as one path can join the executable directory to the plist name.
        let path = |text: &str, id: &str| {
            reveal(
                line(text, 13., true)
                    .with_name(id)
                    .with_ellipsis_mode(agg_gui::EllipsisMode::PathMiddle),
            )
        };
        let bottom = row()
            .add_flex(
                scope::programs(&d, i, f).unwrap_or_else(|| path(&r[2], "startup-program")),
                1.,
            )
            .add(Box::new(label(f, "·", 13.).with_color(caption)))
            .add_flex(path(&r[3], "startup-detail"), 1.);
        return card(body.add(fixed(33., Box::new(bar))).add(Box::new(bottom)));
    }
    let value = alternate.filter(|_| !command).unwrap_or(&r[2]);
    let mut detail = line(
        &format!("{}   ·   {}", value, location(&d.report, i, f.language)),
        13.,
        true,
    )
    .with_name("startup-detail");
    if file.is_some() {
        detail = detail.with_ellipsis_mode(agg_gui::EllipsisMode::PathMiddle);
    }
    let mut content = reveal(detail);
    if alternate.is_some() {
        let owner = b.clone();
        content = Box::new(
            agg_gui::widgets::Opacity::from_fn(
                move || owner.startup.command.level().abs(),
                content,
            )
            .with_h_anchor(HAnchor::STRETCH),
        );
    }
    let mut bottom = row().add_flex(content, 1.);
    if copy_path.is_some() {
        bottom = bottom.add(badge());
    }
    body = body.add(fixed(33., Box::new(bar))).add(Box::new(bottom));
    card(body)
}

// Preserve the file extension in narrow columns. For long suffixes
// such as .appref-ms the usual even split can hide part of the suffix.
fn compact(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> String {
    use agg_gui::{elide_text, EllipsisMode::PathMiddle};
    let shown = elide_text(text, width, PathMiddle, &measure);
    if let Some(i) = text.rfind('.') {
        let (stem, ext) = text.split_at(i);
        if !shown.ends_with(ext)
            && !ext.contains(['/', '\\'])
            && measure(ext) + measure("…") <= width
        {
            let stem = elide_text(stem, width - measure(ext), PathMiddle, measure);
            return format!("{stem}{ext}");
        }
    }
    shown
}

// Keep the distinguishing task or application visible alongside the title.
fn package_label(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> String {
    use agg_gui::{elide_text, EllipsisMode::Middle};
    if measure(text) <= width {
        return text.into();
    }
    if let Some((title, suffix)) = text.rsplit_once(" · ") {
        let end = format!("… · {suffix}");
        let available = width - measure(&end);
        if available > 0. {
            let mut prefix = "";
            for (i, c) in title.char_indices() {
                let next = &title[..i + c.len_utf8()];
                if measure(next) > available {
                    break;
                }
                prefix = next;
            }
            if !prefix.is_empty() {
                return format!("{}{end}", prefix.trim_end());
            }
        }
    }
    elide_text(text, width, Middle, measure)
}

pub(super) fn paint_file(
    b: &Browser,
    d: &Listing,
    i: usize,
    cell: &CellInfo<'_>,
    ctx: &mut dyn DrawCtx,
) -> bool {
    if !matches!(cell.col, 1 | 3) {
        return false;
    }
    let name = name(&d.report, i);
    let command = &d.report.rows[i][2];
    let source = source(&d.report, i);
    let value = if cell.col == 1 {
        name
    } else {
        command.as_str()
    };
    let (text, resolved) = match (cell.col, source) {
        (1, Some(StartupSource::Folder)) => {
            if let Some(path) = matched_file(&d.report, i) {
                (path.rsplit('\\').next().unwrap_or(name), false)
            } else if direct_path(name, command).is_some() {
                (name, false)
            } else {
                return false;
            }
        }
        (3, Some(StartupSource::Folder | StartupSource::Registry)) => {
            match direct_path(name, command) {
                Some(path) => (path, false),
                None => (command.as_str(), true),
            }
        }
        (_, Some(StartupSource::LogonTask | StartupSource::PackagedApp)) => (value, false),
        _ if definition_file(&d.report, i) => (value, false),
        _ => return false,
    };
    ctx.set_font_size(13.);
    let width = cell.rect.width - 18.;
    let measure = |s: &str| ctx.measure_text(s).map_or(0., |m| m.width);
    let extra = scope::extra(&d.report, i);
    let shown = if cell.col == 3 && !extra.is_empty() {
        format!(
            "{} {}",
            extra.len() + 1,
            b.state.settings().language.text("programs")
        )
    } else if resolved {
        command::label(text, width, measure)
    } else if cell.col == 1 && source == Some(StartupSource::PackagedApp) {
        package_label(text, width, measure)
    } else {
        compact(text, width, measure)
    };
    draw_text(
        ctx,
        cell.rect,
        &shown,
        false,
        b.reveal.ink(cell.row, cell.visuals.text_color),
    );
    true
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
            (Some(Registration::Web), _) => (fa::GLOBE, Channel::Network),
            (Some(Registration::ClickOnce), _) => (fa::CUBE, Channel::Gpu),
            (Some(Registration::Shortcut), _) => (fa::FILES_O, Channel::Memory),
            (Some(Registration::Executable), _) => (fa::DESKTOP, Channel::Cpu),
            (Some(Registration::ScriptSettings), _) => (fa::FILES_O, Channel::Network),
            (Some(Registration::Script(_)), _) => (fa::CODE, Channel::Network),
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
    if restriction(&d.report, i).is_some() {
        draw_text(
            ctx,
            rect,
            &crate::fonts::fa::CALENDAR.to_string(),
            false,
            b.reveal.ink(cell.row, ink(Channel::Network)),
        );
        rect.x += 21.;
        rect.width -= 21.;
    } else if !d.stale && item.editable && !b.state.replaying() {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_arguments_are_not_a_direct_startup_file() {
        assert!(direct_path("Calendar.url", r"C:\folder.exe\Calendar.url").is_some());
        for command in [
            r"C:\Apps\Browser.EXE Docs\Calendar.url",
            r"C:\Apps\Viewer.cmd ..\Calendar.url",
            r#""C:\Apps\Viewer.exe" "C:\Shared\Calendar.url""#,
        ] {
            assert!(direct_path("Calendar.url", command).is_none(), "{command}");
        }
    }

    #[test]
    fn narrow_package_names_keep_the_qualifier() {
        for id in ["Backup", "Calendar", "日程"] {
            let title = format!("Studio Creative Collection · {id}");
            let shown = super::package_label(&title, 16., |s| s.chars().count() as f64);
            assert!(shown.starts_with("Stud") && shown.ends_with(id), "{shown}");
            assert!(shown.chars().count() <= 16);
        }
    }

    #[test]
    fn narrow_file_columns_keep_the_actual_suffix() {
        for file in [
            "Operations Dashboard.appref-ms",
            "Archive.url.disabled",
            "Launch team portal.website",
            "Resumen diario.UrL",
            "Informe de actividad del equipo.WsF",
            "Inventory for the current week.VbS",
            "Update calendar reminders.Js",
        ] {
            let path = format!(r"\\Server\Shared Folder\Startup\{file}");
            let quoted = format!("\"{path}\"");
            assert_eq!(direct_path(file, &quoted), Some(path.as_str()));
            let suffix = &file[file.rfind('.').unwrap()..];
            for text in [file, path.as_str()] {
                for width in [12, 16, 22, 31, 80] {
                    let shown = compact(text, width as f64, |s| s.chars().count() as f64);
                    assert!(
                        shown.chars().count() <= width && shown.ends_with(suffix),
                        "{shown}"
                    );
                }
            }
        }
    }
}
