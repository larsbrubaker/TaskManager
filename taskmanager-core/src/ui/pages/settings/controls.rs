//! Bind each panel to the current preferences without replacing focused widgets.
//! Combo boxes defer reading their cell while a popup is open.
use super::*;
use std::{cell::Cell, rc::Rc};

pub(super) struct Controls {
    pub(super) state: AppState,
    version: u64,
    meter_deadlines: Vec<Rc<Cell<Option<web_time::Instant>>>>,
    bindings: Vec<Box<dyn Fn(Settings)>>,
}

impl Controls {
    pub(super) fn new(state: &AppState) -> Self {
        Self {
            state: state.clone(),
            version: state.settings_version(),
            bindings: Vec::new(),
            meter_deadlines: Vec::new(),
        }
    }

    pub(super) fn register_meter(&mut self) -> Rc<Cell<Option<web_time::Instant>>> {
        let deadline = Rc::new(Cell::new(None));
        self.meter_deadlines.push(deadline.clone());
        deadline
    }

    pub(super) fn meter_deadline(&self) -> Option<web_time::Instant> {
        self.meter_deadlines.iter().filter_map(|d| d.get()).min()
    }

    fn bind<T: Copy + 'static>(&mut self, read: impl Fn(Settings) -> T + 'static) -> Rc<Cell<T>> {
        let cell = Rc::new(Cell::new(read(self.state.settings())));
        let target = cell.clone();
        self.bindings
            .push(Box::new(move |prefs| target.set(read(prefs))));
        cell
    }

    pub(super) fn sync(&mut self) {
        let version = self.state.settings_version();
        if version != self.version {
            let prefs = self.state.settings();
            for apply in &self.bindings {
                apply(prefs);
            }
            self.version = version;
        }
    }
    pub(super) fn menu<T: Copy + PartialEq + 'static, const N: usize>(
        &mut self,
        f: &Fonts,
        id: &str,
        get: fn(Settings) -> T,
        choices: [(T, &'static str); N],
        update: fn(&mut Settings, T),
    ) -> View {
        let state = self.state.clone();
        let selected = self.bind(move |prefs| {
            let current = get(prefs);
            choices
                .iter()
                .position(|v| v.0 == current)
                .unwrap_or_default()
        });
        let widget = ComboBox::new(
            choices.iter().map(|v| f.tr(v.1)).collect(),
            selected.get(),
            f.ui.clone(),
        )
        .with_selected_cell(selected)
        .with_h_anchor(HAnchor::STRETCH)
        .with_v_anchor(VAnchor::CENTER)
        .with_name(id)
        .on_change(move |index| {
            if let Some(&(value, _)) = choices.get(index) {
                state.edit_settings(|prefs| update(prefs, value))
            }
        });
        Box::new(
            SizedBox::new()
                .with_width(182.)
                .with_height(32.)
                .with_v_anchor(VAnchor::CENTER)
                .with_child(Box::new(widget)),
        )
    }
    pub(super) fn switch(
        &mut self,
        id: &str,
        get: fn(Settings) -> bool,
        update: fn(&mut Settings, bool),
    ) -> View {
        let state = self.state.clone();
        let current = self.bind(get);
        let fps = self.bind(|s| s.motion.fps());
        Box::new(
            ToggleSwitch::new(current.get())
                .with_state_cell(current)
                .with_animation_fps(move || fps.get())
                .with_name(id)
                .with_v_anchor(VAnchor::CENTER)
                .on_change(move |on| state.edit_settings(|prefs| update(prefs, on))),
        )
    }
}
