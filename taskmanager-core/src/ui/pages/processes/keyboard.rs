//! Keyboard control of the process list. agg-gui's table turns the vertical
//! keys into row numbers; here they become the process or group they name,
//! so a live resort moves the current row along with it. The current row is
//! the selected process, or the group in `Browser::group` while there is one.
//! Left and Right come from the table's host (`actions.rs`), which also keeps
//! the current row in view while the list gives up space.
use super::*;
use agg_gui::TableKeyboard;

pub(super) fn control(browser: &Rc<Browser>) -> TableKeyboard {
    let (current, moved, entered) = (browser.clone(), browser.clone(), browser.clone());
    TableKeyboard::new(move || current.current_row(), move |to| moved.go(to.row))
        .on_activate(move |row| entered.activate(row))
        .focus_id(actions::FOCUS)
        .reveal_cell(browser.reveal_row.clone())
}

/// The row that `rows[index]` is listed under: its group, or its parent in
/// the tree. Search results are flat and have neither.
fn parent(rows: &[Entry], index: usize) -> Option<usize> {
    let above = rows.get(..index)?;
    match rows.get(index)? {
        Entry::Group(..) => None,
        Entry::Process(_) => above.iter().rposition(|e| matches!(e, Entry::Group(..))),
        Entry::Tree { depth, .. } => above
            .iter()
            .rposition(|e| matches!(e, Entry::Tree { depth: d, .. } if d < depth)),
    }
}

/// How the last layout left the list, for [`Browser::keep_in_view`].
#[derive(Default)]
pub(super) struct Seen {
    height: f64,
    offset: f64,
    current: (Option<ProcessKey>, Option<String>),
    in_view: bool,
}

impl Browser {
    /// What is current, whichever row it is on.
    fn current(&self) -> (Option<ProcessKey>, Option<String>) {
        (self.state.selected_process(), self.group.borrow().clone())
    }

    /// Whether any of the current row is in a view of `height` at `offset`.
    fn in_view(&self, offset: f64, height: f64) -> bool {
        self.current_row().is_some_and(|row| {
            let top = row as f64 * actions::ROW;
            top < offset + height && top + actions::ROW > offset
        })
    }

    pub(super) fn seen(&self, offset: f64, height: f64) -> Seen {
        Seen {
            height,
            offset,
            current: self.current(),
            in_view: self.in_view(offset, height),
        }
    }

    /// Before a layout that gives the list `height`: when it loses space, keep
    /// a current row in view that was, but leave one the user scrolled away.
    pub(super) fn keep_in_view(&self, last: &Seen, offset: f64, height: f64) {
        // A resort may have moved the row since the last layout. Only a scroll
        // or another current row changes whether the user had it in view.
        let was = if last.offset == offset && last.current == self.current() {
            last.in_view
        } else {
            self.in_view(offset, last.height)
        };
        // Some frames of the panel's slide take no whole pixel off the list,
        // and a resort must not carry the row away in one of those.
        if was && (height < last.height || self.motion.properties.opening()) {
            self.reveal_row.set(true);
        }
    }

    fn current_row(&self) -> Option<usize> {
        let rows = self.rows.borrow();
        if let Some(name) = self.group.borrow().as_ref() {
            return rows.iter().position(|e| e.is_group(name));
        }
        let key = self.state.selected_process()?;
        rows.iter().position(|e| e.key() == Some(key))
    }

    /// Make `row` current, selecting its process as a click does.
    fn go(&self, row: usize) {
        let (key, group) = match self.rows.borrow().get(row) {
            Some(Entry::Group(name, _)) => (None, Some(name.clone())),
            Some(entry) => (entry.key(), None),
            None => return,
        };
        self.select(key);
        self.group.replace(group);
    }

    fn activate(&self, row: usize) {
        // Only the button may answer a pending confirmation.
        if self.confirm.get().is_some() {
            return;
        }
        let key = self.rows.borrow().get(row).and_then(Entry::key);
        match key {
            Some(key) => actions::Action::Properties.invoke(self, key),
            None => self.flip(row),
        }
    }

    /// Toggle a group or branch. The next Left or Right may come before the
    /// next frame, so list the rows this opens or closes at once.
    fn flip(&self, row: usize) {
        self.toggle(row, 0);
        self.refresh();
    }

    /// Open or close the current row, or step to its first child or its
    /// parent when it already is. Whether there is a current row.
    pub(super) fn disclose(&self, open: bool) -> bool {
        let Some(row) = self.current_row() else {
            return false;
        };
        let (flip, target) = {
            let (rows, q) = (self.rows.borrow(), self.query.borrow());
            let expanded = match &rows[row] {
                Entry::Group(name, _) => Some(!q.is_collapsed(name)),
                Entry::Tree {
                    key, branch: true, ..
                } => Some(!q.folded.contains(key)),
                _ => None,
            };
            let target = if open {
                // The only child may be this monitor, hidden from the list.
                Some(row + 1).filter(|child| parent(&rows, *child) == Some(row))
            } else {
                parent(&rows, row)
            };
            (expanded == Some(!open), target)
        };
        if flip {
            self.flip(row);
        } else if let Some(target) = target {
            self.go(target);
        }
        self.reveal_row.set(true);
        agg_gui::animation::request_layout();
        true
    }
}
