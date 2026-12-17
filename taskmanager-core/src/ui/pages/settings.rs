//! The settings page owns its controls. Live samples refresh just the preview,
//! leaving open menus, focus, scroll position and switch animations intact.
mod controls;
mod floating;
mod meter;
use controls::Controls;
mod navigation;
mod preview;
mod updates;
use super::{performance::fixed, *};
use crate::theme::caption_color;
use crate::ui::SecondaryButton as _;
use crate::{
    fonts::fa,
    format::TemperatureUnit,
    settings::{DisplayFont, MeterIcon, Motion, SampleInterval, Settings, Spacing, Span},
    ThemeChoice,
};
use agg_gui::{Button, ComboBox, Rebuilder, SizedBox, ToggleSwitch};
pub(in crate::ui) use navigation::Navigation;
use navigation::Section;

fn group(f: &Fonts, icon: char, name: &'static str, items: Vec<View>) -> Section {
    section(f, icon, name, None, items)
}
fn section(
    f: &Fonts,
    icon: char,
    name: &'static str,
    extra: Option<View>,
    items: Vec<View>,
) -> Section {
    section_rows(
        f,
        icon,
        name,
        extra,
        items.into_iter().map(|item| (ROW, item)),
    )
}

fn section_rows(
    f: &Fonts,
    icon: char,
    name: &'static str,
    extra: Option<View>,
    items: impl IntoIterator<Item = (f64, View)>,
) -> Section {
    let mut body = column().with_gap(2.);
    let mut height = 60.;
    for (row_height, item) in items {
        body = body.add(item);
        height += row_height + 2.;
    }
    let mut heading = row()
        .add(Box::new(
            label(f, icon.to_string(), 17.).with_color(current_visuals().accent),
        ))
        .add(Box::new(label(f, f.tr(name), 17.).with_bold(true)));
    if let Some(control) = extra {
        heading = heading.add_flex(control, 1.);
    }
    Section {
        name,
        icon,
        height,
        heading: fixed(30., Box::new(heading.with_v_anchor(VAnchor::STRETCH))),
        body,
    }
}
const ROW: f64 = 44.;

fn option(f: &Fonts, title: &str, hint: &str, control: View) -> View {
    described_option(f, title, Box::new(option_hint(f, hint)), control)
}

// Keep the chart and all seven graph controls together at 800 × 600.
// Menus retain their second line for the longer, state-dependent hints.
fn graph_switch(f: &Fonts, title: &str, hint: &str, control: View) -> (f64, View) {
    let height = 24.;
    let hint = option_hint(f, hint).with_name(format!("{}-hint", control.id().unwrap_or(title)));
    let line = row()
        .with_v_anchor(VAnchor::STRETCH)
        .with_inner_padding(agg_gui::Insets::symmetric(4., 0.))
        .add(Box::new(label(f, f.tr(title), 14.)))
        .add_flex(Box::new(hint), 1.)
        .add(control);
    (height, fixed(height, Box::new(line)))
}

fn option_hint(f: &Fonts, hint: &str) -> Label {
    let hint = f.tr(hint);
    label(f, hint, 12.)
        .with_h_anchor(HAnchor::STRETCH)
        .with_color(caption_color(&current_visuals()))
        .with_ellipsis_if_clipped(true)
        .with_tooltip(hint)
}

// The highlighted card tints its fill towards the accent. Use that less
// favorable background for small colored captions in either theme.
fn result_color(v: &agg_gui::theme::Visuals, color: Color) -> Color {
    color.with_contrast(v.window_fill.lerp(v.accent, 0.055), 4.6)
}

/// Anchor the reveal to receipt so returning to Settings never replays an old result.
fn result_caption(s: &AppState, received: Option<web_time::Instant>, text: Label) -> View {
    use crate::ui::instruments::transition::Transition;
    let Some(start) = received else {
        return Box::new(text);
    };
    let fade = std::cell::RefCell::new(Transition::navigation_at(
        0.65,
        1.,
        s.settings().motion,
        start,
    ));
    let state = s.clone();
    Box::new(
        agg_gui::widgets::Opacity::from_fn(
            move || fade.borrow_mut().tick_with_motion(state.settings().motion),
            Box::new(row().add_flex(Box::new(text), 1.)),
        )
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER),
    )
}

fn shortcut(s: &AppState, f: &Fonts, controls: &mut Controls) -> View {
    let (key, state, fonts) = (s.clone(), s.clone(), f.clone());
    let caption = Rebuilder::new(
        move || key.shortcut_version(),
        move || {
            let f = &fonts;
            let v = current_visuals();
            let status = state.shortcut_result();
            let (hint, color) = match &status {
                None if !state.settings().global_shortcut => (
                    "Bring TaskManager forward from any app if the shortcut is free.",
                    caption_color(&v),
                ),
                None => ("Registering shortcut…", caption_color(&v)),
                Some(Ok(())) => (
                    "Active. Bring TaskManager forward from any app.",
                    v.success_color(),
                ),
                Some(Err(_)) => ("Shortcut unavailable.", v.warning_color()),
            };
            let mut text = option_hint(f, hint)
                .with_name("shortcut-hint")
                .with_color(result_color(&v, color));
            if let Some(Err(error)) = status {
                text = text.with_tooltip(f.language.desktop_notice(&error));
            }
            result_caption(&state, state.shortcut_result_at(), text)
        },
    )
    .with_h_anchor(HAnchor::STRETCH);
    let (key, state, fonts) = (s.clone(), s.clone(), f.clone());
    let retry = Rebuilder::new(
        move || key.shortcut_version(),
        move || {
            if !matches!(state.shortcut_result(), Some(Err(_))) {
                return Box::new(SizedBox::new().with_width(0.).with_height(0.));
            }
            let retry = state.clone();
            Box::new(
                Button::new(fonts.tr("Retry"), fonts.ui.clone())
                    .secondary()
                    .with_name("retry-shortcut")
                    .with_v_anchor(VAnchor::CENTER)
                    .on_click(move || retry.retry_shortcut()),
            )
        },
    )
    .with_v_anchor(VAnchor::CENTER);
    let actions = FlexRow::new()
        .with_fit_width(true)
        .with_gap(10.)
        .with_v_anchor(VAnchor::CENTER)
        .add(Box::new(retry))
        .add(controls.switch(
            "pref-shortcut",
            |p| p.global_shortcut,
            |p, v| p.global_shortcut = v,
        ));
    described_option(
        f,
        "Control + Shift + Escape",
        Box::new(caption),
        Box::new(actions),
    )
}

fn close_hint(state: &AppState, f: &Fonts) -> View {
    use crate::settings::CloseAction;
    let (key, state, fonts) = (state.clone(), state.clone(), f.clone());
    Box::new(
        Rebuilder::new(
            move || key.close_action() as u64,
            move || {
                let hint = match state.close_action() {
                    CloseAction::Exit => "Closing quits TaskManager.",
                    CloseAction::Minimize => "Closing minimizes the window and keeps sampling.",
                    CloseAction::Hide => "Closing hides the window. Reopen it from the tray menu.",
                };
                Box::new(option_hint(&fonts, hint).with_name("close-hint"))
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn spacing_hint(state: &AppState, f: &Fonts) -> View {
    let (key, state, fonts) = (state.clone(), state.clone(), f.clone());
    Box::new(
        Rebuilder::new(
            move || key.settings_version(),
            move || {
                let prefs = state.settings();
                let hint = match prefs.spacing {
                    Spacing::Fit | Spacing::Uniform if prefs.compress => {
                        "Compression uses equal widths for groups of readings."
                    }
                    Spacing::Fit => "Recent readings get more room on the right.",
                    Spacing::Uniform => "Spread readings evenly across the chart.",
                    _ => "Show as many columns as fit at this spacing.",
                };
                Box::new(option_hint(&fonts, hint).with_name("spacing-hint"))
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn motion_hint(state: &AppState, f: &Fonts) -> View {
    let (key, state, fonts) = (state.clone(), state.clone(), f.clone());
    // Only replace the caption. An OS change must not close the open menu.
    Box::new(
        Rebuilder::new(
            move || {
                let p = key.settings();
                if p.follow_system_motion {
                    u64::from(p.motion.fps()) + 1
                } else {
                    0
                }
            },
            move || {
                let p = state.settings();
                let hint = if !p.follow_system_motion {
                    "Turn off animation to update only on changes."
                } else if p.motion == Motion::Off {
                    "Reduced motion is on. One update per sample."
                } else {
                    "60 fps unless the system reduces motion."
                };
                Box::new(option_hint(&fonts, hint).with_name("motion-hint"))
            },
        )
        .with_h_anchor(HAnchor::STRETCH),
    )
}

fn described_option(f: &Fonts, title: &str, hint: View, control: View) -> View {
    let description = FlexColumn::new()
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER)
        .with_gap(2.)
        .add(Box::new(
            label(f, f.tr(title), 14.)
                .with_h_anchor(HAnchor::STRETCH)
                .with_ellipsis_if_clipped(true)
                .with_tooltip(f.tr(title)),
        ))
        .add(hint);
    fixed(
        ROW,
        Box::new(
            row()
                .with_v_anchor(VAnchor::STRETCH)
                .with_padding(4.)
                .add_flex(Box::new(description), 1.)
                .add(control),
        ),
    )
}
pub fn window(s: &AppState, f: &Fonts) -> View {
    let (key, state, fonts) = (s.clone(), s.clone(), f.clone());
    let motion = s.clone();
    let navigation = Navigation::default();
    let body = Rebuilder::new(
        move || key.appearance_version(),
        move || content(&state, &fonts.localized(&state), true, navigation.clone()),
    )
    .with_h_anchor(HAnchor::STRETCH)
    .with_v_anchor(VAnchor::STRETCH);
    floating::constrain(
        agg_gui::Window::new("Settings", f.ui.clone(), Box::new(body))
            .with_bounds(agg_gui::Rect::new(268., 76., 740., 560.))
            .with_title_cell(s.settings_title())
            .with_visible_cell(s.settings_window())
            .with_visibility_fps(move || motion.settings().motion.fps())
            .with_constrain(true)
            .with_min_size(agg_gui::Size::new(560., 340.))
            .with_name("floating-settings"),
    )
}

pub(in crate::ui) fn build(s: &AppState, f: &Fonts, navigation: Navigation) -> View {
    content(s, f, false, navigation)
}
fn content(s: &AppState, f: &Fonts, floating: bool, navigation: Navigation) -> View {
    let mut controls = Controls::new(s);
    use crate::language::Language;
    let language = controls.menu(
        f,
        "pref-language",
        |p| p.language,
        [
            (Language::English, "English"),
            (Language::Spanish, "Español"),
        ],
        |p, v| p.language = v,
    );
    let appearance = section(
        f,
        fa::PAINT_BRUSH,
        "Appearance",
        Some(Box::new(
            row()
                .add_flex(Box::new(agg_gui::Spacer::new()), 1.)
                .add(Box::new(
                    label(f, f.tr("Language"), 14.)
                        .with_name("language-label")
                        .with_tooltip(f.tr("Choose the language for the interface.")),
                ))
                .add(language),
        )),
        vec![
            option(
                f,
                "App theme",
                "Match the system or choose a fixed appearance.",
                controls.menu(
                    f,
                    "pref-theme",
                    |p| p.theme,
                    ThemeChoice::ALL.map(|t| (t, t.label())),
                    |p, v| p.theme = v,
                ),
            ),
            option(
                f,
                "Temperature",
                "Applies to readings and sensor ranges.",
                controls.menu(
                    f,
                    "pref-temperature",
                    |p| p.temperature,
                    [
                        (TemperatureUnit::Celsius, "Celsius (°C)"),
                        (TemperatureUnit::Fahrenheit, "Fahrenheit (°F)"),
                    ],
                    |p, v| p.temperature = v,
                ),
            ),
            option(
                f,
                "Display font",
                "Choose the typeface for instrument readings.",
                controls.menu(
                    f,
                    "pref-font",
                    |p| p.display_font,
                    [
                        (DisplayFont::NotoSans, "Noto Sans"),
                        (DisplayFont::CascadiaCode, "Cascadia Code"),
                    ],
                    |p, v| p.display_font = v,
                ),
            ),
            described_option(
                f,
                "Animation rate",
                motion_hint(s, f),
                controls.menu(
                    f,
                    "pref-motion",
                    |p| (!p.follow_system_motion).then_some(p.motion),
                    [
                        (None, "Match System"),
                        (Some(Motion::Off), "Off"),
                        (Some(Motion::Fps30), "30 fps"),
                        (Some(Motion::Fps60), "60 fps"),
                        (Some(Motion::Fps120), "120 fps"),
                    ],
                    |p, rate| {
                        p.follow_system_motion = rate.is_none();
                        if let Some(rate) = rate {
                            p.motion = rate;
                        }
                    },
                ),
            ),
        ],
    );
    let graphs = section_rows(
        f,
        fa::LINE_CHART,
        "Graphs",
        Some(navigation.preview().controls(s, f)),
        vec![
            graph_switch(
                f,
                "Smooth curves",
                "Round transitions between adjacent readings.",
                controls.switch("pref-smooth", |p| p.smooth, |p, v| p.smooth = v),
            ),
            (
                ROW,
                described_option(
                    f,
                    "Sample spacing",
                    spacing_hint(s, f),
                    controls.menu(
                        f,
                        "pref-spacing",
                        |p| p.spacing,
                        [
                            (Spacing::Fit, "Recent detail"),
                            (Spacing::Px2, "2 px"),
                            (Spacing::Px4, "4 px"),
                            (Spacing::Px8, "8 px"),
                            (Spacing::Px12, "12 px"),
                            (Spacing::Px16, "16 px"),
                            (Spacing::Uniform, "Even spacing"),
                        ],
                        |p, v| p.spacing = v,
                    ),
                ),
            ),
            graph_switch(
                f,
                "Color by resource",
                "Give each resource a distinct chart color.",
                controls.switch("pref-color", |p| p.colored, |p, v| p.colored = v),
            ),
            graph_switch(
                f,
                "Dashed secondary lines",
                "Identify overlays such as kernel time.",
                controls.switch("pref-dashes", |p| p.dashed, |p, v| p.dashed = v),
            ),
            graph_switch(
                f,
                "Compress older history",
                "Average groups of 2, 4 and 8 readings.",
                controls.switch("pref-compress", |p| p.compress, |p, v| p.compress = v),
            ),
            (
                ROW,
                option(
                    f,
                    "History length",
                    "Change the number of points in each chart.",
                    controls.menu(
                        f,
                        "pref-span",
                        |p| p.span,
                        [
                            (Span::Normal, "1×   60 points"),
                            (Span::Double, "2×   120 points"),
                            (Span::Quad, "4×   240 points"),
                        ],
                        |p, v| p.span = v,
                    ),
                ),
            ),
            (
                ROW,
                described_option(
                    f,
                    "Sampling interval",
                    Box::new(
                        option_hint(f, "Live only. Replay keeps the original timing.")
                            .with_name("interval-hint"),
                    ),
                    controls.menu(
                        f,
                        "pref-interval",
                        |p| p.interval,
                        [
                            SampleInterval::Half,
                            SampleInterval::One,
                            SampleInterval::Two,
                            SampleInterval::Three,
                            SampleInterval::Four,
                            SampleInterval::Five,
                        ]
                        .map(|interval| (interval, interval.label())),
                        |p, v| p.interval = v,
                    ),
                ),
            ),
        ],
    );
    let mut process = vec![option(
        f,
        "CPU per logical processor",
        "Show one fully occupied logical processor as 100%.",
        controls.switch("pref-per-core", |p| p.per_core, |p, v| p.per_core = v),
    )];
    if s.is_desktop() && !s.services().is_some_and(|svc| svc.is_demo()) {
        process.push(option(
            f,
            "Include TaskManager",
            "Show this app in process lists and owner totals.",
            controls.switch("pref-self", |p| p.show_self, |p, v| p.show_self = v),
        ));
    }
    let mut sections = vec![
        appearance,
        graphs,
        group(f, fa::LIST_ALT, "Processes", process),
    ];
    if s.is_desktop() {
        let meters = navigation.meters();
        sections.push(group(
            f,
            fa::DESKTOP,
            "Desktop",
            vec![
                meter::summary(s, f),
                described_option(
                    f,
                    "Live Dock or taskbar icon",
                    Box::new(
                        option_hint(f, "Show live activity in the app icon.")
                            .with_tooltip(
                                f.tr("Show current activity in the app icon where supported."),
                            )
                            .with_name("pref-live-icon-hint"),
                    ),
                    controls.meter_menu(
                        f,
                        "pref-live-icon",
                        meters.app,
                        |p| p.live_icon,
                        |p, v| p.live_icon = v,
                    ),
                ),
                described_option(
                    f,
                    "Menu bar or system tray",
                    Box::new(
                        option_hint(f, "Add a live meter with a quick access menu.")
                            .with_tooltip(
                                f.tr("Show a live meter with a menu to reopen, configure or quit."),
                            )
                            .with_name("pref-tray-hint"),
                    ),
                    controls.meter_menu(f, "pref-tray", meters.tray, |p| p.tray, |p, v| p.tray = v),
                ),
                shortcut(s, f, &mut controls),
            ],
        ));
    }
    let mut window = vec![option(
        f,
        "Open Settings in a floating window",
        "Keep your current page visible the next time you open Settings.",
        controls.switch(
            "pref-floating",
            |p| p.floating_settings,
            |p, v| p.floating_settings = v,
        ),
    )];
    if s.is_desktop() {
        window.push(described_option(
            f,
            "Hide on close",
            close_hint(s, f),
            controls.switch("pref-hide", |p| p.hide_on_close, |p, v| p.hide_on_close = v),
        ));
        window.push(option(
            f,
            "Always on top",
            "Keep TaskManager above other windows.",
            controls.switch("pref-top", |p| p.always_on_top, |p, v| p.always_on_top = v),
        ));
    }
    if s.is_desktop() {
        let quit = s.clone();
        window.push(option(
            f,
            "Quit TaskManager",
            "Stop sampling and exit. Save any recording first.",
            Box::new(
                Button::new(f.tr("Quit"), f.ui.clone())
                    .secondary()
                    .with_v_anchor(VAnchor::CENTER)
                    .with_name("pref-quit")
                    .on_click(move || quit.request_quit()),
            ),
        ));
    }
    sections.push(group(f, fa::COLUMNS, "Window", window));
    if s.updates_enabled() {
        sections.push(updates::panel(s, f, &mut controls));
    }
    let open = s.clone();
    let demo = s.services().is_some_and(|svc| svc.is_demo());
    let about = option(
        f,
        &format!("TaskManager {}", env!("CARGO_PKG_VERSION")),
        "Rust and agg-gui   ·   MIT license",
        if demo {
            Box::new(
                label(f, f.tr("Demo machine"), 14.).with_color(caption_color(&current_visuals())),
            )
        } else {
            Box::new(
                Button::new(f.tr("View releases"), f.ui.clone())
                    .secondary()
                    .with_v_anchor(VAnchor::CENTER)
                    .on_click(move || {
                        if open.updates_enabled() {
                            open.open_releases();
                        } else if let Some(service) = open.services() {
                            let _ = service.open_url(crate::state::updates::RELEASES);
                        }
                    }),
            )
        },
    );
    sections.push(group(f, fa::INFO_CIRCLE, "About", vec![about]));
    let (key, status, fonts) = (s.clone(), s.clone(), f.clone());
    let notice = Rebuilder::new(
        move || key.settings_version(),
        move || {
            if let Some(err) = status.settings_banner() {
                navigation::notice(&fonts, err)
            } else {
                Box::new(SizedBox::new().with_height(0.))
            }
        },
    )
    .with_h_anchor(HAnchor::STRETCH);
    let content = navigation::build(controls, f, sections, floating, navigation);
    Box::new(
        column()
            .with_gap(0.)
            .add(Box::new(notice))
            .add_flex(content, 1.),
    )
}

#[test]
fn captions_keep_contrast_on_plain_and_highlighted_cards() {
    fn luminance(c: Color) -> f32 {
        let linear = |x: f32| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    for dark in [true, false] {
        let v = crate::theme::visuals(dark);
        for color in [v.success_color(), v.warning_color(), v.accent] {
            let text = result_color(&v, color);
            for bg in [v.window_fill, v.window_fill.lerp(v.accent, 0.055)] {
                let ratio = text.quantized_to_rgba8().contrast(bg);
                assert!(ratio >= 4.5, "dark={dark} {color:?} contrast={ratio}");
            }
        }
        let text = caption_color(&v);
        for bg in [v.window_fill, v.window_fill.lerp(v.accent, 0.055)] {
            let a = luminance(bg) + 0.05;
            let b = luminance(bg.lerp(text, text.a)) + 0.05;
            let ratio = a.max(b) / a.min(b);
            assert!(ratio >= 4.5, "dark={dark} contrast={ratio}");
        }
    }
}
