//! Port of `packages/app-client/src/composables/usePinnedOrdering.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::pinned_sessions::{
    insertPinnedOrderKey, pinSessionId, pinnedSessionKey, pinnedWorkspaceKey,
    reconcilePinnedOrder, splitPinnedOrder, unpinSessionId, PinnedInsertTarget,
};
use crate::packages::app_core::src::lib::workspace_order::{moveInOrder, DropPosition};
use std::collections::HashSet;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePinnedOrdering.ts";
pub const TS_LINES: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinnedOrderingState {
    pub pinned_order: Vec<String>,
    pub pinned_workspace_ids: Vec<String>,
    pub pinned_session_ids: Vec<String>,
}

impl PinnedOrderingState {
    fn reconciled_order(&self) -> Vec<String> {
        reconcilePinnedOrder(&self.pinned_order, &self.pinned_workspace_ids, &self.pinned_session_ids)
    }

    fn commit_order(&mut self, next_order: Vec<String>) {
        self.pinned_order = next_order;
        let (workspace_ids, session_ids) = splitPinnedOrder(&self.pinned_order);
        self.pinned_workspace_ids = workspace_ids;
        self.pinned_session_ids = session_ids;
    }

    fn place_key(&mut self, key: &str, target: Option<&PinnedInsertTarget>) {
        let next = insertPinnedOrderKey(&self.reconciled_order(), key, target);
        self.commit_order(next);
    }

    pub fn pin_session(&mut self, id: &str, target: Option<&PinnedInsertTarget>) {
        if target.is_none() && self.pinned_session_ids.iter().any(|item| item == id) { return; }
        self.pinned_session_ids = pinSessionId(self.pinned_session_ids.clone(), id);
        self.place_key(&pinnedSessionKey(id), target);
    }

    pub fn unpin_session(&mut self, id: &str) {
        let next = unpinSessionId(self.pinned_session_ids.clone(), id);
        let key = pinnedSessionKey(id);
        self.pinned_order.retain(|item| item != &key);
        self.pinned_session_ids = next;
    }

    pub fn unpin_sessions(&mut self, ids: &[String]) {
        let stale: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let keys: Vec<String> = ids.iter().map(|id| pinnedSessionKey(id)).collect();
        self.pinned_order.retain(|item| !keys.contains(item));
        self.pinned_session_ids.retain(|id| !stale.contains(id.as_str()));
    }

    pub fn toggle_pin_session(&mut self, id: &str) {
        if self.pinned_session_ids.iter().any(|item| item == id) { self.unpin_session(id); } else { self.pin_session(id, None); }
    }

    pub fn pin_workspace(&mut self, id: &str, target: Option<&PinnedInsertTarget>) {
        if target.is_none() && self.pinned_workspace_ids.iter().any(|item| item == id) { return; }
        if !self.pinned_workspace_ids.iter().any(|item| item == id) {
            self.pinned_workspace_ids.push(id.to_string());
        }
        self.place_key(&pinnedWorkspaceKey(id), target);
    }

    pub fn unpin_workspace(&mut self, id: &str) {
        let key = pinnedWorkspaceKey(id);
        self.pinned_order.retain(|item| item != &key);
        if !self.pinned_workspace_ids.iter().any(|item| item == id) { return; }
        self.pinned_workspace_ids.retain(|existing| existing != id);
    }

    pub fn toggle_pin_workspace(&mut self, id: &str) {
        if self.pinned_workspace_ids.iter().any(|item| item == id) { self.unpin_workspace(id); } else { self.pin_workspace(id, None); }
    }

    pub fn reorder_pinned(&mut self, from_key: &str, to_key: &str, position: DropPosition) {
        let base = self.reconciled_order();
        let next = moveInOrder(&base, from_key, to_key, position);
        if next == base { return; }
        self.commit_order(next);
    }
}

pub fn use_pinned_ordering() -> PinnedOrderingState {
    PinnedOrderingState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn pins_unpins_and_reorders_sessions_and_workspaces() {
        let mut state = use_pinned_ordering();
        state.pin_session("s1", None);
        state.pin_session("s2", None);
        state.pin_session("s2", None);
        state.pin_workspace("w1", None);
        assert_eq!(state.pinned_order, vec!["session:s1", "session:s2", "ws:w1"]);
        let target = PinnedInsertTarget { key: "session:s1".into(), position: DropPosition::Before };
        state.pin_workspace("w2", Some(&target));
        assert_eq!(state.pinned_order, vec!["ws:w2", "session:s1", "session:s2", "ws:w1"]);
        assert_eq!(state.pinned_workspace_ids, vec!["w2", "w1"]);
        state.reorder_pinned("ws:w1", "ws:w2", DropPosition::Before);
        assert_eq!(state.pinned_order[0], "ws:w1");
        state.toggle_pin_session("s1");
        assert_eq!(state.pinned_session_ids, vec!["s2"]);
        state.unpin_sessions(&["s2".into()]);
        assert_eq!(state.pinned_session_ids, Vec::<String>::new());
        state.toggle_pin_workspace("w1");
        assert_eq!(state.pinned_workspace_ids, vec!["w2"]);
    }
}