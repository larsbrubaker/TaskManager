//! Presentation choices for one page visit. Keep them across Settings and
//! appearance changes, never the reports, selected rows or pending actions.
use super::*;

/// An index into one completed scan, never a row in a different report.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskScope {
    Type(usize),
    Folder(usize),
}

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
    // The same startup menu index can mean a status or a source.
    pub category: Cell<(usize, bool)>,
    pub scan_index: Cell<usize>,
    pub disk_sidebar: Rc<Cell<f64>>,
    pub scope: Cell<Option<DiskScope>>,
    pub disk_group: Rc<Cell<usize>>,
    pub treemap: Rc<Cell<bool>>,
    pub expanded: Rc<Cell<bool>>,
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
