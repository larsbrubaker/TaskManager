//! Presentation choices for one page visit. Keep them across Settings and
//! appearance changes, never the reports, selected rows or pending actions.
//! The one exception is the group header the process list's keys are on.
use super::*;

#[derive(Default)]
pub(crate) struct Browse {
    pub search: Rc<RefCell<String>>,
    pub sort: Cell<Option<(usize, bool)>>,
    pub hardware: Rc<crate::ui::pages::hardware::Presentation>,
    pub performance: crate::ui::pages::performance::Presentation,
    pub energy_motion: std::cell::OnceCell<Rc<crate::ui::pages::performance::EnergyRankings>>,
    pub process_motion: std::cell::OnceCell<Rc<crate::ui::pages::processes::Presentation>>,
    pub process_mode: Cell<usize>,
    pub process_scroll: Rc<Cell<f64>>,
    /// The group that is the process list's current row, by name.
    pub process_group: Rc<RefCell<Option<String>>>,
    // The same startup menu index can mean a status or a source.
    pub category: Cell<(usize, bool)>,
}

impl Browse {
    pub fn query(&self) -> String {
        self.search.borrow().trim().to_lowercase()
    }

    pub fn filter(&self, by_source: bool) -> usize {
        let (index, source) = self.category.get();
        if by_source == source {
            index
        } else {
            0
        }
    }
}

impl AppState {
    pub(crate) fn browse(&self) -> Rc<Browse> {
        self.inner.browse.borrow().clone()
    }

    pub(super) fn reset_browse(&self) {
        // Detach any callbacks still owned by the outgoing widget tree.
        self.inner.browse.replace(Rc::default());
    }
}
