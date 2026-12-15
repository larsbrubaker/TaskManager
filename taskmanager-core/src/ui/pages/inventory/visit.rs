//! Retain the outstanding request, last good report and animation clocks
//! when appearance changes replace the widgets during a page visit.
use super::*;
use std::cell::OnceCell;

#[derive(Default)]
pub(in crate::ui) struct Visit {
    browser: OnceCell<Rc<Browser>>,
    disk: OnceCell<Rc<disk::Disk>>,
    language: Cell<Option<Language>>,
}

pub fn build(state: &AppState, fonts: &Fonts) -> View {
    Rc::new(Visit::default()).build(state, fonts)
}

impl Visit {
    pub(in crate::ui) fn build(self: &Rc<Self>, state: &AppState, fonts: &Fonts) -> View {
        let current = self.clone();
        let (key, s, f) = (state.clone(), state.clone(), fonts.clone());
        Box::new(
            Rebuilder::new(
                move || u64::from(key.services().is_some()),
                move || {
                    if !s.replaying() && s.services().is_none() {
                        return Box::new(label(&f, f.tr("Waiting for system services…"), 15.));
                    }
                    current.browser(&s, &f)
                },
            )
            .with_h_anchor(HAnchor::STRETCH)
            .with_v_anchor(VAnchor::STRETCH),
        )
    }
    fn browser(&self, state: &AppState, fonts: &Fonts) -> View {
        use Request::*;
        let request = match state.page() {
            Page::StartupApps => Startup,
            Page::Services => Services,
            Page::Drivers => Drivers,
            Page::InstalledApps => Applications,
            Page::Connections => Connections,
            _ => Volumes,
        };
        if request == Volumes {
            return disk::build(self.disk.get_or_init(|| disk::new(state)).clone(), fonts);
        }
        let b = self
            .browser
            .get_or_init(|| {
                let b = listing(state, request);
                b.load(request);
                b
            })
            .clone();
        if let Some(previous) = self.language.replace(Some(fonts.language)) {
            // A rebuilt prompt must never inherit an unsubmitted confirmation.
            b.startup.confirm.set(false);
            b.jobs.confirm.set(None);
            if !b.apps.removing.get() {
                b.apps.reset();
            }
            if previous != fonts.language {
                b.relocalize(fonts.language);
            }
        }
        motion::wrap(b.clone(), content(b, state, fonts, request))
    }
}

impl Browser {
    fn relocalize(&self, language: Language) {
        let mut data = self.data.borrow_mut();
        let before = std::mem::take(&mut data.visible);
        let selected = data.selected;
        data.filter(self.request.get(), language);
        if before != data.visible {
            self.selection.clear();
            self.reveal.clear();
            self.scroll.set(Some(
                data.visible
                    .iter()
                    .position(|&i| Some(i) == data.selected)
                    .unwrap_or(0),
            ));
        }
        if selected != data.selected {
            self.drivers.clear();
            self.selection.forget_details();
        }
    }
}
