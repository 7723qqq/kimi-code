//! Port of `packages/app-core/src/client/rowMemo.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::packages::app_core::src::client::types::{Session, WorkspaceGroup};

pub const TS_SOURCE: &str = "packages/app-core/src/client/rowMemo.ts";
pub const TS_LINES: usize = 58;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RowMemo", "type"),
    ("createRowMemo", "function"),
    ("createSessionRowMemo", "function"),
    ("createWorkspaceGroupMemo", "function"),
];

pub struct RowMemo<T: Clone> {
    key_of: Rc<dyn Fn(&T) -> String>,
    equal: Rc<dyn Fn(&T, &T) -> bool>,
    prev_rows: Vec<T>,
    prev_by_key: HashMap<String, T>,
}

impl<T: Clone> RowMemo<T> {
    pub fn new(
        key_of: impl Fn(&T) -> String + 'static,
        equal: impl Fn(&T, &T) -> bool + 'static,
    ) -> Self {
        Self {
            key_of: Rc::new(key_of),
            equal: Rc::new(equal),
            prev_rows: Vec::new(),
            prev_by_key: HashMap::new(),
        }
    }

    pub fn stabilize(&mut self, next: &[T]) -> Vec<T> {
        let mut by_key: HashMap<String, T> = HashMap::new();
        let mut unchanged = next.len() == self.prev_rows.len();
        let mut rows = Vec::with_capacity(next.len());
        for (index, row) in next.iter().enumerate() {
            let key = (self.key_of)(row);
            let kept = match self.prev_by_key.get(&key) {
                Some(prev) if (self.equal)(prev, row) => prev.clone(),
                _ => row.clone(),
            };
            by_key.insert((self.key_of)(&kept), kept.clone());
            if unchanged {
                let same = self
                    .prev_rows
                    .get(index)
                    .map(|old| (self.equal)(old, &kept))
                    .unwrap_or(false);
                if !same {
                    unchanged = false;
                }
            }
            rows.push(kept);
        }
        self.prev_by_key = by_key;
        if unchanged {
            return self.prev_rows.clone();
        }
        self.prev_rows = rows.clone();
        rows
    }
}

pub fn createRowMemo<T: Clone + 'static>(
    key_of: impl Fn(&T) -> String + 'static,
    equal: impl Fn(&T, &T) -> bool + 'static,
) -> RowMemo<T> {
    RowMemo::new(key_of, equal)
}

pub fn create_session_row_memo() -> RowMemo<Session> {
    createRowMemo::<Session>(|row| row.id.clone(), |prev, next| prev == next)
}

pub fn createSessionRowMemo() -> RowMemo<Session> {
    create_session_row_memo()
}

pub struct WorkspaceGroupMemo {
    session_memos: HashMap<String, RowMemo<Session>>,
    group_memo: RowMemo<WorkspaceGroup>,
}

impl WorkspaceGroupMemo {
    pub fn new() -> Self {
        Self {
            session_memos: HashMap::new(),
            group_memo: createRowMemo::<WorkspaceGroup>(
                |group| group.workspace.id.clone(),
                |prev, next| prev == next,
            ),
        }
    }

    pub fn stabilize(&mut self, groups: &[WorkspaceGroup]) -> Vec<WorkspaceGroup> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stabilized: Vec<WorkspaceGroup> = Vec::with_capacity(groups.len());
        for group in groups {
            let id = group.workspace.id.clone();
            seen.insert(id.clone());
            let memo = self
                .session_memos
                .entry(id)
                .or_insert_with(create_session_row_memo);
            let sessions = memo.stabilize(&group.sessions);
            if sessions == group.sessions {
                stabilized.push(group.clone());
            } else {
                let mut next_group = group.clone();
                next_group.sessions = sessions;
                stabilized.push(next_group);
            }
        }
        self.session_memos.retain(|id, _| seen.contains(id));
        self.group_memo.stabilize(&stabilized)
    }

    pub fn tracked_workspace_count(&self) -> usize {
        self.session_memos.len()
    }
}

impl Default for WorkspaceGroupMemo {
    fn default() -> Self {
        Self::new()
    }
}

pub fn create_workspace_group_memo() -> WorkspaceGroupMemo {
    WorkspaceGroupMemo::new()
}

pub fn createWorkspaceGroupMemo() -> WorkspaceGroupMemo {
    create_workspace_group_memo()
}

fn shallow_equal_row<T: PartialEq>(a: &T, b: &T) -> bool {
    a == b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::WorkspaceView;

    #[derive(Clone, Debug, PartialEq)]
    struct Row {
        id: String,
        v: i32,
    }

    #[core::prelude::v1::test]
    fn keeps_equal_rows_and_replaces_changed() {
        let mut memo = createRowMemo(|r: &Row| r.id.clone(), |a, b| a.v == b.v);
        let a1 = memo.stabilize(&[Row { id: "a".into(), v: 1 }, Row { id: "b".into(), v: 2 }]);
        let a2 = memo.stabilize(&[Row { id: "a".into(), v: 1 }, Row { id: "b".into(), v: 3 }]);
        assert_eq!(a1.len(), 2);
        assert_eq!(a2[1].v, 3);
        assert_eq!(a2[0].v, 1);
    }

    #[core::prelude::v1::test]
    fn session_and_workspace_group_memos_prune_removed_workspaces() {
        let mut sm = createSessionRowMemo();
        let s1 = Session {
            id: "s1".into(),
            title: "First".into(),
            ..Default::default()
        };
        let s2 = Session {
            id: "s2".into(),
            title: "Second".into(),
            ..Default::default()
        };
        let out = sm.stabilize(&[s1.clone(), s2.clone()]);
        assert_eq!(out.len(), 2);
        assert_eq!(sm.stabilize(&[s1.clone(), s2.clone()]), out);

        let mut gm = createWorkspaceGroupMemo();
        let g1 = WorkspaceGroup {
            workspace: WorkspaceView {
                id: "ws-1".into(),
                name: "One".into(),
                ..Default::default()
            },
            sessions: vec![s1.clone()],
            ..Default::default()
        };
        let g2 = WorkspaceGroup {
            workspace: WorkspaceView {
                id: "ws-2".into(),
                name: "Two".into(),
                ..Default::default()
            },
            sessions: vec![s2.clone()],
            ..Default::default()
        };
        let first = gm.stabilize(&[g1.clone(), g2]);
        assert_eq!(first.len(), 2);
        assert_eq!(gm.tracked_workspace_count(), 2);

        let pruned = gm.stabilize(&[g1]);
        assert_eq!(pruned.len(), 1);
        assert_eq!(pruned[0].workspace.id, "ws-1");
        assert_eq!(gm.tracked_workspace_count(), 1);
    }
}
