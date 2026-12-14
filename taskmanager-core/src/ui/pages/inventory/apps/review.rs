//! Keep the scope of each removal visible through the confirmation.
use super::*;
use crate::platform::inventory::Row;

pub(super) fn notice(f: &Fonts, note: agg_gui::Label, message: &str, selected: bool) -> View {
    if message != crate::platform::inventory::apps::DEPENDENTS {
        return Box::new(note);
    }
    if !selected {
        return Box::new(agg_gui::Spacer::new());
    }
    let color = ink(Channel::Energy);
    let contents = row()
        .with_gap(6.)
        .add(Box::new(
            label(f, fa::INFO_CIRCLE.to_string(), 14.).with_color(color),
        ))
        .add_flex(Box::new(note.with_dim(false)), 1.);
    fixed(
        32.,
        Box::new(
            Container::new()
                .with_name("app-dependency-notice")
                .with_h_anchor(HAnchor::STRETCH)
                .with_v_anchor(VAnchor::STRETCH)
                .with_corner_radius(7.)
                .with_background(color.with_alpha(0.12))
                .with_padding(6.)
                .add(Box::new(contents)),
        ),
    )
}

pub(super) fn source(kind: PackageSource, details: bool) -> &'static str {
    match kind {
        PackageSource::Debian if details => "System package",
        PackageSource::Debian => "Debian",
        PackageSource::Rpm => "RPM",
        PackageSource::FlatpakUser => "Flatpak · Current user",
        PackageSource::FlatpakSystem => "Flatpak · All users",
        PackageSource::Msix if details => "MSIX / AppX",
        PackageSource::Msix => "MSIX",
    }
}

pub(super) fn launchers<'a>(report: &'a Report, app: &Application) -> Vec<&'a Row> {
    let Some(id) = app.package.as_deref().filter(|_| {
        matches!(
            app.package_source,
            PackageSource::Debian | PackageSource::Rpm
        )
    }) else {
        return vec![];
    };
    let source = app.package_source;
    let mut rows: Vec<_> = report
        .rows
        .iter()
        .zip(&report.apps)
        .filter(|(_, a)| a.package_source == source && a.package.as_deref() == Some(id))
        .map(|(r, _)| r)
        .collect();
    rows.sort_unstable();
    rows
}

pub(super) fn scope(f: &Fonts, n: usize, height: f64) -> View {
    let text = if n == 0 {
        label(f, f.tr("Current user"), 13.).with_name("app-removal-scope")
    } else {
        let noun = f.tr(if n == 1 { "launcher" } else { "launchers" });
        label(f, format!("{n} {noun}"), 13.).with_name("app-package-count")
    }
    .with_color(ink(Channel::Energy))
    .with_bold(true);
    Box::new(
        agg_gui::widgets::Opacity::from_fn(move || height / 84., Box::new(text))
            .with_v_anchor(VAnchor::CENTER),
    )
}

pub(super) fn caption(source: &str, app: &Application) -> String {
    if app.package_source.flatpak() {
        if let Some((_, branch)) = app.package.as_deref().and_then(|id| id.rsplit_once('/')) {
            return format!("{source} · {branch}");
        }
    }
    source.into()
}

fn retained<'a>(
    apps: &'a [Application],
    source: PackageSource,
    id: &str,
) -> Option<&'a Application> {
    apps.iter().find(|a| {
        a.package_source.flatpak() && a.package_source != source && a.package.as_deref() == Some(id)
    })
}

// Package names have no spaces. Prefer a break between identity fields.
fn reference_lines(id: &str) -> String {
    let mut lines = Vec::new();
    let mut rest = id;
    while let Some((end, _)) = rest.char_indices().nth(28) {
        let split = rest[..end].rfind('_').map_or(end, |i| i + 1);
        lines.push(&rest[..split]);
        rest = &rest[split..];
    }
    lines.push(rest);
    lines.join("\n")
}

pub(super) fn members(
    f: &Fonts,
    rows: &[&Row],
    apps: &[Application],
    source: PackageSource,
    id: &str,
    editable: bool,
) -> FlexColumn {
    let mut list = column().with_gap(6.);
    if source == PackageSource::Msix {
        if editable {
            list = list.add(Box::new(
                line(f, f.tr("Local app data may be deleted."), 13.)
                    .with_name("msix-warning")
                    .with_bold(true),
            ));
        }
        return list
            .add(Box::new(
                line(f, f.tr("Installed reference"), 12.).with_dim(true),
            ))
            .add(Box::new(
                label(f, reference_lines(id), 12.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_wrap(true)
                    .with_tooltip(id)
                    .with_name("msix-reference"),
            ));
    }
    if source.flatpak() {
        list = list
            .add(Box::new(
                line(f, f.tr("Installed reference"), 12.).with_dim(true),
            ))
            .add(Box::new(line(f, id, 13.).with_name("flatpak-ref")));
        if editable {
            let scope = if source == PackageSource::FlatpakUser {
                "Removes this app for your account only."
            } else {
                "Removes this app for all users."
            };
            list = list
                .add(Box::new(
                    line(f, f.tr(scope), 13.).with_name("flatpak-scope"),
                ))
                .add(Box::new(
                    line(f, f.tr("App data and related extensions are kept."), 13.).with_dim(true),
                ));
            if source == PackageSource::FlatpakSystem {
                list = list.add(Box::new(
                    line(f, f.tr("The system may ask for authorization."), 13.)
                        .with_name("flatpak-authorization")
                        .with_dim(true),
                ));
            }
            if let Some(other) = retained(apps, source, id) {
                let title = if other.package_source == PackageSource::FlatpakUser {
                    "Your personal copy stays installed"
                } else {
                    "System copy stays installed"
                };
                let color = ink(Channel::Network);
                let mut status = row()
                    .with_padding(8.)
                    .with_gap(6.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_background(color.with_alpha(0.09))
                    .add_flex(
                        Box::new(
                            line(f, f.tr(title), 13.)
                                .with_name("flatpak-retained")
                                .with_bold(true)
                                .with_color(color),
                        ),
                        1.,
                    );
                if let Some(size) = other.size {
                    status = status.add(Box::new(
                        label(f, format_bytes(size), 13.).with_color(color),
                    ));
                }
                list = list.add(Box::new(status));
            }
        }
        return list;
    }
    if editable {
        for warning in [
            "Removes this package for all users.",
            "The system may ask for authorization.",
        ] {
            list = list.add(Box::new(line(f, f.tr(warning), 13.).with_dim(true)));
        }
    }
    list = list.add(Box::new(line(
        f,
        &format!("{} ({})", f.tr("Package launchers"), rows.len()),
        15.,
    )));
    for (i, r) in rows.iter().enumerate() {
        let entry = column()
            .with_gap(2.)
            .add(Box::new(
                line(f, &r[0], 14.).with_name(format!("package-member-{i}")),
            ))
            .add(Box::new(line(f, &r[3], 11.5).with_dim(true)));
        list = list.add(fixed(48., Box::new(entry)));
    }
    list
}

pub(super) fn installer_details(f: &Fonts, code: &str) -> FlexColumn {
    column()
        .with_gap(6.)
        .add(Box::new(line(f, f.tr("Product code"), 12.).with_dim(true)))
        .add(Box::new(line(f, code, 11.).with_name("app-product-code")))
        .add(Box::new(
            label(
                f,
                f.tr("Save your work and close the app before continuing."),
                13.,
            )
            .with_h_anchor(HAnchor::STRETCH)
            .with_dim(true)
            .with_wrap(true)
            .with_name("app-installer-warning"),
        ))
}

pub(super) fn review(b: &Rc<Browser>, f: &Fonts, name: &str, app: &Application) -> View {
    let height = b.apps.height.get();
    let fade = |start: f64, end: f64, child: View| -> View {
        let alpha = (height - start) / (end - start);
        Box::new(
            agg_gui::widgets::Opacity::from_fn(move || alpha, child)
                .with_h_anchor(HAnchor::STRETCH),
        )
    };
    let mut body = column().with_gap(4.);
    let ready = b.apps.review.get();
    let cancel_button = || {
        let cancel = b.clone();
        Box::new(
            Button::new(f.tr("Cancel"), f.ui.clone())
                .secondary()
                .with_enabled_fn(move || ready)
                .with_cancel_action()
                .with_name("app-cancel")
                .on_click(move || cancel.apps.animate(&cancel, false)),
        )
    };
    if height >= 38. {
        let count = b.apps.files.borrow().len() + 1;
        let text = match &app.package {
            Some(_)
                if app.package_source.flatpak() || app.package_source == PackageSource::Msix =>
            {
                format!("{} {name}?", f.tr("Remove"))
            }
            Some(id) => format!("{} {id}?", f.tr("Remove")),
            None => format!("{} {}?", f.tr("Uninstall"), name),
        };
        let title_size = if app.windows_installer { 13. } else { 14. };
        let mut head = row().add_flex(
            Box::new(line(f, &text, title_size).with_name("app-removal-title")),
            1.,
        );
        if app.package.is_some() && app.package_source != PackageSource::Msix {
            let scope = if app.package_source == PackageSource::FlatpakUser {
                "Current user"
            } else {
                "All users"
            };
            head = head.add(Box::new(
                label(f, f.tr(scope), 13.)
                    .with_color(ink(Channel::Energy))
                    .with_bold(true)
                    .with_name("app-removal-scope"),
            ));
        } else if app.windows_installer {
            // Give the full Installer action its own line even at 800 × 600.
            head = head.with_gap(4.).add(cancel_button());
        } else if app.package.is_none() {
            head = head.add(Box::new(
                label(
                    f,
                    format!(
                        "{} {}",
                        count,
                        f.tr(if count == 1 { "item" } else { "items" })
                    ),
                    13.,
                )
                .with_name("app-removal-count"),
            ));
        }
        body = body.add(fade(38., 67., Box::new(head)));
    }
    if height >= 64. {
        let confirm = b.clone();
        let actions = if app.windows_installer {
            row()
        } else {
            row().add(cancel_button())
        };
        let button = Button::new(
            f.tr(if app.package_source == PackageSource::Msix {
                "Remove app"
            } else if app.package_source.flatpak() {
                "Remove Flatpak"
            } else if app.package.is_some() {
                "Remove package"
            } else if app.windows_installer {
                "Continue in Windows Installer"
            } else {
                "Move to Trash"
            }),
            f.ui.clone(),
        )
        .with_name("app-confirm")
        .with_enabled_fn(move || ready && height == 84.)
        .on_click(move || remove(&confirm));
        let button = if app.windows_installer {
            button.with_font_size(13.)
        } else {
            button
        };
        body = body.add(fade(64., 84., Box::new(actions.add(Box::new(button)))));
    }
    fade(0., 48., card(body))
}

#[test]
fn retained_copy_requires_the_same_reference_in_the_other_scope() {
    let id = "app/org.example.Editor/x86_64/stable";
    let mut apps = [Application {
        package: Some(id.into()),
        package_source: PackageSource::FlatpakUser,
        ..Default::default()
    }];
    let check = |apps: &[Application]| retained(apps, PackageSource::FlatpakUser, id).is_some();
    assert!(!check(&apps));
    apps[0].package_source = PackageSource::FlatpakSystem;
    assert!(check(&apps));
    apps[0].package = Some("app/org.example.Editor/x86_64/beta".into());
    assert!(!check(&apps));
    assert_eq!(caption("Flatpak", &apps[0]), "Flatpak · beta");
}
