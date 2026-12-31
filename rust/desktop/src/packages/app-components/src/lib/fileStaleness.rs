//! Port of packages/app-components/src/lib/fileStaleness.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditToolBlock {
    pub id: String,
    pub name: String,
    pub status: String,
    pub arg: String,
}

fn is_edit_kind(name: &str) -> bool {
    matches!(normalizeToolName(name).as_str(), "edit" | "multi_edit" | "write")
}

fn tool_file_path(arg: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(arg).ok()?;
    let obj = parsed.as_object()?;
    for key in ["path", "file_path", "filePath", "filename"] {
        if let Some(value) = obj.get(key).and_then(Value::as_str) {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn normalize_path_key(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    if replaced.starts_with("//") {
        return format!("//{}", replaced[2..].to_lowercase());
    }
    let b = replaced.as_bytes();
    if replaced.starts_with('/') || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':') {
        replaced.trim_end_matches('/').to_lowercase()
    } else {
        replaced.trim_end_matches('/').to_string()
    }
}

fn tool_path_keys(path: &str, cwd: Option<&str>) -> Vec<String> {
    let norm = path.replace('\\', "/");
    let is_absolute = norm.starts_with('/')
        || norm.starts_with("//")
        || (norm.len() > 2 && norm.as_bytes()[0].is_ascii_alphabetic() && norm.as_bytes()[1] == b':');
    if is_absolute || cwd.is_none() {
        return vec![normalize_path_key(path)];
    }
    let cwd = cwd.unwrap_or("").trim_end_matches('/');
    vec![normalize_path_key(path), normalize_path_key(&format!("{}/{}", cwd, norm))]
}

pub fn completed_edit_tool_ids(turn_tools: &[EditToolBlock]) -> Vec<String> {
    turn_tools
        .iter()
        .filter(|tool| tool.status == "ok" && is_edit_kind(&tool.name))
        .map(|tool| tool.id.clone())
        .collect()
}

pub fn running_edit_tool_ids(turn_tools: &[EditToolBlock]) -> Vec<String> {
    turn_tools
        .iter()
        .filter(|tool| tool.status == "running" && is_edit_kind(&tool.name))
        .map(|tool| tool.id.clone())
        .collect()
}

pub fn turn_file_edit_counts<F: Fn(&str) -> bool>(
    turn_tools: &[EditToolBlock],
    cwd: Option<&str>,
    skip_tool_id: Option<F>,
) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for tool in turn_tools {
        if tool.status != "ok" || !is_edit_kind(&tool.name) {
            continue;
        }
        if skip_tool_id.as_ref().is_some_and(|skip| skip(&tool.id)) {
            continue;
        }
        let Some(path) = tool_file_path(&tool.arg) else { continue };
        for key in tool_path_keys(&path, cwd) {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
}

pub fn edited_file_count(turns: &[Vec<EditToolBlock>], cwd: Option<&str>) -> usize {
    let mut paths = std::collections::HashSet::new();
    let mut unnamed = 0usize;
    for tools in turns {
        for tool in tools {
            if tool.status != "ok" || !is_edit_kind(&tool.name) {
                continue;
            }
            if let Some(path) = tool_file_path(&tool.arg) {
                if let Some(last) = tool_path_keys(&path, cwd).last() {
                    paths.insert(last.clone());
                }
            } else {
                unnamed += 1;
            }
        }
    }
    paths.len() + unnamed
}

pub fn is_stale_since(
    markers: &HashMap<String, String>,
    snapshot: &HashMap<String, Option<String>>,
    keys: &[String],
) -> bool {
    keys.iter().any(|key| markers.get(key) != snapshot.get(key).and_then(|v| v.as_ref()))
}

pub fn edited_file_markers(turns: &[(String, Vec<EditToolBlock>)]) -> HashMap<String, String> {
    let mut markers = HashMap::new();
    for (turn_id, blocks) in turns {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for block in blocks {
            if is_edit_kind(&block.name) {
                if let Some(path) = tool_file_path(&block.arg) {
                    *counts.entry(normalize_path_key(&path)).or_insert(0) += 1;
                }
            }
        }
        for (path_key, count) in counts {
            markers.insert(path_key, format!("{turn_id}:{count}"));
        }
    }
    markers
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn block(id: &str, name: &str, status: &str, arg: &str) -> EditToolBlock {
        EditToolBlock { id: id.into(), name: name.into(), status: status.into(), arg: arg.into() }
    }

    #[core::prelude::v1::test]
    fn filters_edit_tools_and_counts_paths() {
        let tools = vec![
            block("1", "Edit", "ok", r#"{"path":"src/a.ts"}"#),
            block("2", "write", "ok", r#"{"file_path":"src/b.ts"}"#),
            block("3", "read", "ok", r#"{"path":"src/a.ts"}"#),
            block("4", "multi_edit", "running", r#"{"path":"src/a.ts"}"#),
        ];
        assert_eq!(completed_edit_tool_ids(&tools), vec!["1", "2"]);
        assert_eq!(running_edit_tool_ids(&tools), vec!["4"]);
        let counts = turn_file_edit_counts(&tools, Some("/repo"), None::<fn(&str) -> bool>);
        assert_eq!(counts.get("src/a.ts"), Some(&1));
        assert_eq!(counts.get("/repo/src/a.ts"), Some(&1));
        assert_eq!(edited_file_count(&[tools], Some("/repo")), 2);
    }

    #[core::prelude::v1::test]
    fn compares_snapshot_markers() {
        let mut markers = HashMap::new();
        markers.insert("a".to_string(), "t1:1".to_string());
        let mut snapshot = HashMap::new();
        snapshot.insert("a".to_string(), Some("t1:1".to_string()));
        assert!(!is_stale_since(&markers, &snapshot, &["a".to_string()]));
        snapshot.insert("a".to_string(), Some("t2:1".to_string()));
        assert!(is_stale_since(&markers, &snapshot, &["a".to_string()]));
    }
}