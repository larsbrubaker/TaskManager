//! A screen reader on the [`Harness`]: reads the app and acts on it through the
//! same `AccessTree` as the native shell.
use super::Harness;
use agg_gui::{AccessAction, AccessNodeId, AccessRole, AccessSnapshotNode, AccessTree};

pub struct Reader {
    pub h: Harness,
    pub tree: AccessTree,
}

impl Reader {
    pub fn new(h: Harness) -> Self {
        let mut reader = Self {
            h,
            tree: AccessTree::new(),
        };
        reader.frame();
        reader
    }

    pub fn frame(&mut self) {
        self.h.frame();
        self.tree.update(&self.h.app, "TaskManager");
    }

    pub fn of_role(&self, role: AccessRole) -> Vec<AccessSnapshotNode> {
        let mut nodes = self.tree.full().expect("updated").nodes;
        nodes.retain(|n| n.node.role == role);
        nodes
    }

    /// The names of the parts of this kind, from the top.
    pub fn names(&self, role: AccessRole) -> Vec<String> {
        let mut nodes = self.of_role(role);
        nodes.sort_by(|a, b| {
            (a.bounds.y, a.bounds.x)
                .partial_cmp(&(b.bounds.y, b.bounds.x))
                .unwrap()
        });
        nodes.into_iter().filter_map(|n| n.node.name).collect()
    }

    /// The one row that says `text`.
    pub fn row(&self, text: &str) -> AccessSnapshotNode {
        let mut rows = self.of_role(AccessRole::Row);
        rows.retain(|n| n.node.name.as_deref().is_some_and(|n| n.contains(text)));
        assert_eq!(rows.len(), 1, "rows of {text}");
        rows.remove(0)
    }

    /// Ask for `action`; whether it was done.
    pub fn ask(&mut self, id: AccessNodeId, action: &AccessAction) -> bool {
        let done = self.tree.perform(&mut self.h.app, id, action);
        self.frame();
        done
    }

    pub fn press(&mut self, id: AccessNodeId) {
        assert!(self.ask(id, &AccessAction::Click));
    }

    pub fn press_header(&mut self, name: &str) {
        let mut headers = self.of_role(AccessRole::ColumnHeader);
        headers.retain(|n| n.node.name.as_deref() == Some(name));
        self.press(headers[0].id);
    }
}
