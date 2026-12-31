//! Port of `packages/app-client/src/composables/useCliSessionImportActions.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useCliSessionImportActions.ts";
pub const TS_LINES: usize = 20;

pub trait CliSessionImportStore {
    fn import_sessions(&self, ids: &[String]) -> Vec<Value>;
}

#[derive(Default)]
pub struct DesktopCliSessionImportStore;

impl CliSessionImportStore for DesktopCliSessionImportStore {
    fn import_sessions(&self, _ids: &[String]) -> Vec<Value> { Vec::new() }
}

pub trait SessionListStore {
    fn load_first_workspace_page(&self, workspace_id: &str);
}

#[derive(Default)]
pub struct DesktopSessionListStore;

impl SessionListStore for DesktopSessionListStore {
    fn load_first_workspace_page(&self, _workspace_id: &str) {}
}

pub fn import_sessions(
    store: &impl CliSessionImportStore,
    session_list: &impl SessionListStore,
    sessions: &[Value],
) -> Vec<Value> {
    let ids: Vec<String> = sessions
        .iter()
        .map(|s| s.get("id").and_then(Value::as_str).unwrap_or("").to_string())
        .collect();
    let results = store.import_sessions(&ids);
    let succeeded_ids: Vec<&str> = results
        .iter()
        .filter(|item| item.get("ok").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|item| item.get("id").and_then(Value::as_str))
        .collect();
    let mut workspace_ids: Vec<String> = Vec::new();
    for session in sessions {
        let id = session.get("id").and_then(Value::as_str).unwrap_or("");
        if succeeded_ids.contains(&id) {
            if let Some(ws) = session.get("workspaceId").and_then(Value::as_str) {
                if !workspace_ids.iter().any(|w| w == ws) {
                    workspace_ids.push(ws.to_string());
                }
            }
        }
    }
    for ws in workspace_ids {
        session_list.load_first_workspace_page(&ws);
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    struct Store;
    impl CliSessionImportStore for Store {
        fn import_sessions(&self, ids: &[String]) -> Vec<Value> {
            ids.iter().map(|id| json!({"id": id, "ok": id != "s2"})).collect()
        }
    }
    #[derive(Default)]
    struct List(RefCell<Vec<String>>);
    impl SessionListStore for List {
        fn load_first_workspace_page(&self, w: &str) { self.0.borrow_mut().push(w.to_string()); }
    }

    #[core::prelude::v1::test]
    fn imports_and_reloads_succeeded_workspaces_once() {
        let list = List::default();
        let sessions = vec![
            json!({"id": "s1", "workspaceId": "w1"}),
            json!({"id": "s2", "workspaceId": "w2"}),
            json!({"id": "s3", "workspaceId": "w1"}),
        ];
        let result = import_sessions(&Store, &list, &sessions);
        assert_eq!(result.len(), 3);
        assert_eq!(&*list.0.borrow(), &["w1"]);
    }
}