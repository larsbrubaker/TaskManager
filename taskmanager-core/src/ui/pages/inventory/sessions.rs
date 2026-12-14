//! A login snapshot is independent of process ownership. Background service
//! accounts can own processes with no corresponding visible login record.
use super::*;
use crate::ui::SecondaryButton as _;
use std::collections::BTreeMap;

pub(in crate::ui::pages) struct Sessions {
    browser: Rc<Browser>,
}

impl Sessions {
    pub fn new(state: &AppState) -> Rc<Self> {
        let browser = listing(state, Request::Sessions);
        browser.load(Request::Sessions);
        Rc::new(Self { browser })
    }

    pub fn poll(&self) -> u64 {
        if self.browser.version.get() == 0 && self.browser.state.services().is_some() {
            self.browser.load(Request::Sessions);
        }
        self.browser.poll()
    }

    pub fn status_color(status: Option<&str>) -> Color {
        match status {
            Some("Active" | "Signed in") => ink(Channel::Cpu),
            Some("Disconnected") => current_visuals().text_dim,
            _ => current_visuals().text_color,
        }
    }

    pub fn statuses(&self) -> BTreeMap<String, String> {
        let d = self.browser.data.borrow();
        let mut result = BTreeMap::new();
        for [owner, status, ..] in &d.report.rows {
            result
                .entry(owner.clone())
                .and_modify(|existing: &mut String| {
                    if existing != status {
                        *existing = "Signed in".into();
                    }
                })
                .or_insert_with(|| status.clone());
        }
        result
    }

    pub fn panel(self: &Rc<Self>, f: &Fonts, hint: &str) -> View {
        let d = self.browser.data.borrow();
        let count = d.report.rows.len();
        let i = d.selected.unwrap_or(0);
        let entry = d.report.rows.get(i);
        let mut title = f.tr("Login sessions").to_owned();
        if count > 0 {
            title.push_str(&format!(" · {count}"));
        }
        let mut heading = row().with_gap(6.).add_flex(
            Box::new(
                label(f, &title, 17.)
                    .with_h_anchor(HAnchor::STRETCH)
                    .with_ellipsis_if_clipped(true)
                    .with_tooltip(title)
                    .with_strong(true)
                    .with_name("session-count"),
            ),
            1.,
        );
        if count > 1 {
            let button = |id: &'static str, title: &'static str, step: usize| -> View {
                let browser = self.browser.clone();
                Box::new(
                    Button::new(f.tr(title), f.ui.clone())
                        .secondary()
                        .with_font_size(13.)
                        .with_name(id)
                        .on_click(move || {
                            browser.data.borrow_mut().selected = Some((i + step) % count);
                            browser.change();
                        }),
                )
            };
            // Keep the buttons still as the current position gains a digit.
            let digits = count.ilog10() + 1;
            let position = label(f, format!("{} / {count}", i + 1), 14.)
                .with_min_size(agg_gui::Size::new(f64::from(digits) * 18. + 16., 0.))
                .with_align(agg_gui::LabelAlign::Center)
                .with_dim(true)
                .with_name("session-position");
            heading = heading
                .add(button("session-prev", "Previous", count - 1))
                .add(Box::new(position))
                .add(button("session-next", "Next", 1));
        }
        if !self.browser.state.replaying() {
            let s = self.clone();
            heading = heading.add(Box::new(
                Button::new(f.tr("Refresh"), f.ui.clone())
                    .secondary()
                    .with_font_size(13.)
                    .with_enabled_fn({
                        let browser = self.browser.clone();
                        move || browser.loading.get().is_none()
                    })
                    .with_name("session-refresh")
                    .on_click(move || {
                        s.browser.load(Request::Sessions);
                    }),
            ));
        }
        let detail = match entry {
            Some([user, status, terminal, time]) => {
                let mut line = format!("{user}   ·   {terminal}   ·   {}", f.tr(status));
                if !time.is_empty() {
                    line.push_str(&format!("   ·   {time}"));
                }
                line
            }
            None => f.tr(&d.report.note).to_owned(),
        };
        let note = f.tr(&d.report.note);
        let reveal = split::detail_lines(&self.browser, detail.clone(), entry.is_none());
        card(
            column()
                .with_gap(7.)
                .add(Box::new(heading))
                .add(reveal(
                    label(f, &detail, 16.)
                        .with_name("session-detail")
                        .with_color(Self::status_color(entry.map(|record| record[1].as_str())))
                        .with_tooltip(&detail)
                        .with_ellipsis_if_clipped(true),
                ))
                .add(Box::new(
                    label(f, if count > 0 { note } else { "" }, 13.)
                        .with_name("session-note")
                        .with_h_anchor(HAnchor::STRETCH)
                        .with_dim(true)
                        .with_tooltip(note)
                        .with_ellipsis_if_clipped(true),
                ))
                .add(Box::new(
                    label(f, hint, 13.)
                        .with_dim(true)
                        .with_wrap(true)
                        .with_name("process-empty"),
                )),
        )
    }
}
