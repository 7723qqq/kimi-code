//! Port of packages/app-core/src/lib/pinnedSessions.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::workspace_order::DropPosition;

pub const SESSION_ROW_DRAG_MIME: &str = "application/x-kimi-session-row";
pub const WORKSPACE_DRAG_MIME: &str = "application/x-kimi-workspace";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedInsertTarget {
    pub key: String,
    pub position: DropPosition,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinnedEntryKind {
    Workspace,
    Session,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPinnedEntryKey {
    pub kind: PinnedEntryKind,
    pub id: String,
}

pub fn pinnedWorkspaceKey(id: &str) -> String {
    format!("ws:{id}")
}

pub fn pinnedSessionKey(id: &str) -> String {
    format!("session:{id}")
}

pub fn parsePinnedEntryKey(key: &str) -> Option<ParsedPinnedEntryKey> {
    if let Some(id) = key.strip_prefix("ws:") {
        if !id.is_empty() {
            return Some(ParsedPinnedEntryKey {
                kind: PinnedEntryKind::Workspace,
                id: id.to_string(),
            });
        }
        return None;
    }
    if let Some(id) = key.strip_prefix("session:") {
        if !id.is_empty() {
            return Some(ParsedPinnedEntryKey {
                kind: PinnedEntryKind::Session,
                id: id.to_string(),
            });
        }
    }
    None
}

pub fn reconcilePinnedOrder(
    storedOrder: &[String],
    workspaceIds: &[String],
    sessionIds: &[String],
) -> Vec<String> {
    use std::collections::HashSet;
    let mut valid_keys: HashSet<String> = HashSet::new();
    for id in workspaceIds {
        if !id.is_empty() {
            valid_keys.insert(pinnedWorkspaceKey(id));
        }
    }
    for id in sessionIds {
        if !id.is_empty() {
            valid_keys.insert(pinnedSessionKey(id));
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for key in storedOrder {
        if valid_keys.contains(key) && !seen.contains(key) {
            seen.insert(key.clone());
            out.push(key.clone());
        }
    }
    for id in workspaceIds {
        let key = pinnedWorkspaceKey(id);
        if !id.is_empty() && !seen.contains(&key) {
            seen.insert(key.clone());
            out.push(key);
        }
    }
    for id in sessionIds {
        let key = pinnedSessionKey(id);
        if !id.is_empty() && !seen.contains(&key) {
            seen.insert(key.clone());
            out.push(key);
        }
    }
    out
}

pub fn insertPinnedOrderKey(
    order: &[String],
    key: &str,
    target: Option<&PinnedInsertTarget>,
) -> Vec<String> {
    let mut base: Vec<String> = order.iter().filter(|x| x.as_str() != key).cloned().collect();
    if let Some(target) = target {
        if let Some(target_idx) = base.iter().position(|x| x == &target.key) {
            let insert_idx = if target.position == DropPosition::Before {
                target_idx
            } else {
                target_idx + 1
            };
            base.insert(insert_idx, key.to_string());
            return base;
        }
    }
    base.push(key.to_string());
    base
}

pub fn splitPinnedOrder(order: &[String]) -> (Vec<String>, Vec<String>) {
    use std::collections::HashSet;
    let mut workspace_ids = Vec::new();
    let mut session_ids = Vec::new();
    let mut seen_ws: HashSet<String> = HashSet::new();
    let mut seen_sessions: HashSet<String> = HashSet::new();
    for key in order {
        let Some(parsed) = parsePinnedEntryKey(key) else {
            continue;
        };
        match parsed.kind {
            PinnedEntryKind::Workspace => {
                if seen_ws.insert(parsed.id.clone()) {
                    workspace_ids.push(parsed.id);
                }
            }
            PinnedEntryKind::Session => {
                if seen_sessions.insert(parsed.id.clone()) {
                    session_ids.push(parsed.id);
                }
            }
        }
    }
    (workspace_ids, session_ids)
}

pub fn pinSessionId(mut ids: Vec<String>, id: &str) -> Vec<String> {
    if ids.iter().any(|x| x == id) {
        return ids;
    }
    ids.push(id.to_string());
    ids
}

pub fn unpinSessionId(ids: Vec<String>, id: &str) -> Vec<String> {
    if !ids.iter().any(|x| x == id) {
        return ids;
    }
    ids.into_iter().filter(|x| x != id).collect()
}

pub fn partitionByPinned<T: Clone>(
    items: &[(String, T)],
    pinnedIds: &[String],
) -> (Vec<(String, T)>, Vec<(String, T)>) {
    use std::collections::{HashMap, HashSet};
    let pinned_set: HashSet<&str> = pinnedIds.iter().map(String::as_str).collect();
    let mut by_id: HashMap<&str, &T> = HashMap::new();
    let mut unpinned: Vec<(String, T)> = Vec::new();
    for (id, item) in items {
        if pinned_set.contains(id.as_str()) {
            by_id.insert(id.as_str(), item);
        } else {
            unpinned.push((id.clone(), item.clone()));
        }
    }
    let mut pinned: Vec<(String, T)> = Vec::new();
    for id in pinnedIds {
        if let Some(item) = by_id.get(id.as_str()) {
            pinned.push((id.clone(), (*item).clone()));
        }
    }
    (pinned, unpinned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reconciles_and_inserts_pinned_keys() {
        let order = vec!["ws:a".into(), "session:x".into(), "ws:gone".into(), "ws:a".into()];
        let ws = vec!["a".into(), "b".into()];
        let ss = vec!["x".into()];
        assert_eq!(
            reconcilePinnedOrder(&order, &ws, &ss),
            vec!["ws:a", "session:x", "ws:b"]
        );
        let moved = insertPinnedOrderKey(
            &["ws:a".into(), "session:x".into()],
            "session:y",
            Some(&PinnedInsertTarget {
                key: "ws:a".into(),
                position: DropPosition::After,
            }),
        );
        assert_eq!(moved, vec!["ws:a", "session:y", "session:x"]);
        assert_eq!(
            parsePinnedEntryKey("session:abc"),
            Some(ParsedPinnedEntryKey {
                kind: PinnedEntryKind::Session,
                id: "abc".into()
            })
        );
        assert_eq!(splitPinnedOrder(&["ws:a".into(), "ws:b".into(), "session:y".into()]), (vec!["a".to_string(), "b".to_string()], vec!["y".to_string()]));
    }
}