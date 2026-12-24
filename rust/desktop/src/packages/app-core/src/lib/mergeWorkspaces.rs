//! Port of packages/app-core/src/lib/mergeWorkspaces.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

use super::path_basename::path_basename;
use super::root_key::workspaceRootKey;

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn mergeWorkspaces(
    workspaces: &[Value],
    sessions: &[Value],
    hiddenWorkspaceIds: &[String],
    sessionsHasMoreByWorkspace: &Value,
) -> Vec<Value> {
    let hidden: HashSet<&str> = hiddenWorkspaceIds.iter().map(String::as_str).collect();
    let mut id_by_root_key: HashMap<String, String> = HashMap::new();
    for w in workspaces {
        let root = str_field(w, "root").unwrap_or("");
        let key = workspaceRootKey(root);
        if !id_by_root_key.contains_key(&key) {
            id_by_root_key.insert(key, str_field(w, "id").unwrap_or("").to_string());
        }
    }
    let bucket_id_for = |s: &Value| -> String {
        if let Some(wid) = s.get("workspaceId").and_then(Value::as_str) {
            return wid.to_string();
        }
        let cwd = str_field(s, "cwd").unwrap_or("");
        if let Some(id) = id_by_root_key.get(&workspaceRootKey(cwd)) {
            return id.clone();
        }
        cwd.to_string()
    };

    let mut by_id: indexmap_like::OrderedMap = indexmap_like::OrderedMap::new();
    for w in workspaces {
        let id = str_field(w, "id").unwrap_or("");
        if hidden.contains(id) {
            continue;
        }
        if !by_id.contains(id) {
            by_id.insert(id.to_string(), w.clone());
        }
    }
    for s in sessions {
        let cwd = str_field(s, "cwd").unwrap_or("");
        if cwd.is_empty() {
            continue;
        }
        let wid = bucket_id_for(s);
        if hidden.contains(wid.as_str()) {
            continue;
        }
        if !by_id.contains(&wid) {
            let mut obj = Map::new();
            obj.insert("id".into(), Value::String(wid.clone()));
            obj.insert(
                "hostId".into(),
                s.get("hostId").cloned().unwrap_or(Value::Null),
            );
            obj.insert("root".into(), Value::String(cwd.to_string()));
            obj.insert("name".into(), Value::String(path_basename(cwd)));
            obj.insert("kind".into(), Value::String("implicit".to_string()));
            obj.insert("additionalDirs".into(), Value::Array(Vec::new()));
            obj.insert("sessionCount".into(), Value::from(0));
            by_id.insert(wid, Value::Object(obj));
        }
    }

    let mut counts: HashMap<String, i64> = HashMap::new();
    for s in sessions {
        let wid = bucket_id_for(s);
        *counts.entry(wid).or_insert(0) += 1;
    }

    let mut real_set: HashSet<&str> = HashSet::new();
    let mut real_ids: Vec<String> = Vec::new();
    for w in workspaces {
        let id = str_field(w, "id").unwrap_or("");
        if !hidden.contains(id) && real_set.insert(id) {
            real_ids.push(id.to_string());
        }
    }
    let mut derived_ids: Vec<String> = by_id
        .keys()
        .filter(|id| !real_set.contains(id.as_str()))
        .cloned()
        .collect();
    derived_ids.sort_by(|a, b| {
        let ra = by_id.get(a).and_then(|w| str_field(w, "root")).unwrap_or("");
        let rb = by_id.get(b).and_then(|w| str_field(w, "root")).unwrap_or("");
        ra.cmp(rb)
    });

    let mut result = Vec::new();
    for id in real_ids.into_iter().chain(derived_ids) {
        let Some(w) = by_id.get(&id) else { continue };
        let local_count = *counts.get(&id).unwrap_or(&0);
        let has_more_false = sessionsHasMoreByWorkspace
            .get(&id)
            .and_then(Value::as_bool)
            == Some(false);
        let stored_count = w.get("sessionCount").and_then(Value::as_i64).unwrap_or(0);
        let count = if has_more_false {
            local_count
        } else {
            stored_count.max(local_count)
        };
        if str_field(w, "kind") == Some("implicit") && count == 0 {
            continue;
        }
        let mut out = w.clone();
        if let Some(obj) = out.as_object_mut() {
            obj.insert("sessionCount".into(), Value::from(count));
        }
        result.push(out);
    }
    result
}

mod indexmap_like {
    use serde_json::Value;

    pub struct OrderedMap {
        entries: Vec<(String, Value)>,
    }

    impl OrderedMap {
        pub fn new() -> Self {
            Self { entries: Vec::new() }
        }
        pub fn contains(&self, key: &str) -> bool {
            self.entries.iter().any(|(k, _)| k == key)
        }
        pub fn insert(&mut self, key: String, value: Value) {
            self.entries.push((key, value));
        }
        pub fn keys(&self) -> impl Iterator<Item = &String> {
            self.entries.iter().map(|(k, _)| k)
        }
        pub fn get(&self, key: &str) -> Option<&Value> {
            self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn merges_real_implicit_and_counts() {
        let workspaces = vec![json!({
            "id": "w1", "hostId": "local", "root": "C:\\Repo\\", "name": "Repo",
            "kind": "real", "sessionCount": 2
        })];
        let sessions = vec![
            json!({"id": "s1", "cwd": "C:\\Repo\\", "hostId": "local"}),
            json!({"id": "s2", "cwd": "D:\\Other", "hostId": "local"}),
        ];
        let out = mergeWorkspaces(&workspaces, &sessions, &[], &json!({}));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["sessionCount"], 2);
        assert_eq!(out[1]["id"], "D:\\Other");
        assert_eq!(out[1]["kind"], "implicit");
        assert_eq!(out[1]["sessionCount"], 1);
    }
}