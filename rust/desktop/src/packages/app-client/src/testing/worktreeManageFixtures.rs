//! Port of `packages/app-client/src/testing/worktreeManageFixtures.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-client/src/testing/worktreeManageFixtures.ts";
pub const TS_LINES: usize = 29;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeRemovalItem {
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeManageApi {
    pub list_worktrees_calls: Vec<Option<Value>>,
    pub inspect_worktrees_calls: Vec<Vec<String>>,
    pub remove_worktree_calls: Vec<Value>,
}

impl WorktreeManageApi {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn list_worktrees(&mut self, input: Option<Value>) -> Vec<Value> {
        self.list_worktrees_calls.push(input);
        Vec::new()
    }

    pub fn inspect_worktrees(&mut self, paths: Vec<String>) -> Vec<Value> {
        self.inspect_worktrees_calls.push(paths);
        Vec::new()
    }

    pub fn remove_worktree(&mut self, input: Value) -> Value {
        self.remove_worktree_calls.push(input);
        Value::Null
    }
}

pub fn worktree_manage_api() -> WorktreeManageApi {
    WorktreeManageApi::new()
}

pub fn session_ref(id: &str, title: &str, extra: Option<&Value>) -> Value {
    let mut map = Map::new();
    map.insert("id".to_string(), Value::String(id.to_string()));
    map.insert("title".to_string(), Value::String(title.to_string()));
    map.insert("archived".to_string(), Value::Bool(false));
    map.insert("busy".to_string(), Value::Bool(false));
    if let Some(Value::Object(extra)) = extra {
        for (k, v) in extra {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

pub fn removals_settled(removals: &[WorktreeRemovalItem]) -> bool {
    !removals.iter().any(|item| item.state == "waiting" || item.state == "deleting")
}

pub fn when_removals_settled_sync(removals: &[WorktreeRemovalItem]) -> bool {
    removals_settled(removals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn builds_session_refs_and_checks_removal_state() {
        let r = session_ref("s1", "T", Some(&json!({"busy": true, "branch": "main"})));
        assert_eq!(r, json!({"id": "s1", "title": "T", "archived": false, "busy": true, "branch": "main"}));
        let active = vec![WorktreeRemovalItem { state: "waiting".into() }];
        assert!(!removals_settled(&active));
        let done = vec![WorktreeRemovalItem { state: "done".into() }];
        assert!(removals_settled(&done));
        let mut api = worktree_manage_api();
        api.inspect_worktrees(vec!["/a".into()]);
        assert_eq!(api.inspect_worktrees_calls, vec![vec!["/a".to_string()]]);
    }
}