//! Port of `packages/app-components/src/chat/turnFilePathIndex.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{arg_file_path, parse_arg_record};
use crate::packages::app_core::src::client::types::ChatTurn;
use crate::packages::app_core::src::lib::is_absolute_local_path::isAbsoluteLocalPath;
use crate::packages::app_core::src::lib::path_relative_to::path_relative_to;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/turnFilePathIndex.ts";
pub const TS_LINES: usize = 90;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePathResolution { pub path: String, pub assumed: bool }

fn tool_file_path(arg: &str) -> Option<String> {
    arg_file_path(parse_arg_record(arg).as_ref())
}

pub fn turn_tool_file_paths(turn: &ChatTurn) -> Vec<String> {
    turn_tool_args(turn)
        .into_iter()
        .filter_map(|arg| tool_file_path(&arg))
        .collect()
}

fn turn_tool_args(turn: &ChatTurn) -> Vec<String> {
    let mut args = Vec::new();
    for block in &turn.blocks {
        if block.get("kind").and_then(Value::as_str) == Some("tool") {
            let tool = block.get("tool");
            let status = tool.and_then(|t| t.get("status")).and_then(Value::as_str);
            if status != Some("error") {
                if let Some(arg) = tool.and_then(|t| t.get("arg")).and_then(Value::as_str) {
                    args.push(arg.to_string());
                }
            }
        }
    }
    for tool in &turn.tools {
        if tool.status != "error" {
            args.push(tool.arg.clone());
        }
    }
    args
}

fn normalize_link_relative_path(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    replaced.strip_prefix("./").unwrap_or(&replaced).to_string()
}

fn trim_base_dir(cwd: &str) -> String {
    if cwd.chars().count() > 1 {
        cwd.trim_end_matches(['\\', '/']).to_string()
    } else {
        cwd.to_string()
    }
}

fn join_base_dir(base: &str, rel: &str) -> String {
    if base.ends_with(['/', '\\']) { format!("{base}{rel}") } else { format!("{base}/{rel}") }
}

fn normalize_candidate_rel(path: &str) -> Option<String> {
    let rel = normalize_link_relative_path(path);
    if rel.is_empty() || rel.split('/').any(|part| part == "..") { None } else { Some(rel) }
}

pub fn create_cwd_assumed_resolver(cwd: &str) -> Box<dyn Fn(&str) -> Option<FilePathResolution>> {
    let base = trim_base_dir(cwd);
    if base.is_empty() {
        return Box::new(|_| None);
    }
    Box::new(move |path| normalize_candidate_rel(path).map(|rel| FilePathResolution { path: join_base_dir(&base, &rel), assumed: true }))
}

fn allow_case_fold(cwd: &str) -> bool {
    let bytes = cwd.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes.get(2).is_some_and(|b| *b == b'\\' || *b == b'/'))
        || cwd.starts_with("\\\\")
}

pub fn create_chat_file_path_resolver(turn: &ChatTurn, cwd: &str) -> Box<dyn Fn(&str) -> Option<FilePathResolution>> {
    let mut absolute_paths = HashSet::new();
    for arg in turn_tool_args(turn) {
        if let Some(path) = arg_file_path(parse_arg_record(&arg).as_ref()) {
            if isAbsoluteLocalPath(&path) {
                absolute_paths.insert(path);
            }
        }
    }
    struct Candidate { original: String, norm: String, norm_lower: String }
    let candidates: Vec<Candidate> = absolute_paths.into_iter().map(|original| {
        let norm = original.replace('\\', "/");
        let norm_lower = norm.to_lowercase();
        Candidate { original, norm, norm_lower }
    }).collect();
    let base = trim_base_dir(cwd);
    let case_fold = allow_case_fold(cwd);
    let cwd_owned = cwd.to_string();
    Box::new(move |path| {
        let rel = normalize_candidate_rel(path)?;
        let rel_lower = if case_fold { rel.to_lowercase() } else { String::new() };
        let mut exact_by_norm: BTreeMap<String, String> = BTreeMap::new();
        let mut folded_by_norm: BTreeMap<String, String> = BTreeMap::new();
        for candidate in &candidates {
            let suffix = format!("/{rel}");
            if candidate.norm == rel || candidate.norm.ends_with(&suffix) {
                let key = if case_fold { candidate.norm_lower.clone() } else { candidate.norm.clone() };
                exact_by_norm.entry(key).or_insert_with(|| candidate.original.clone());
            } else if case_fold {
                let lower_suffix = format!("/{rel_lower}");
                if candidate.norm_lower == rel_lower || candidate.norm_lower.ends_with(&lower_suffix) {
                    folded_by_norm.entry(candidate.norm_lower.clone()).or_insert_with(|| candidate.original.clone());
                }
            }
        }
        let to_workspace_relative = |abs_path: &str| -> Option<String> {
            if cwd_owned.is_empty() { return None; }
            let rel = path_relative_to(abs_path, &cwd_owned)?;
            if rel.split('/').any(|part| part == "..") { None } else { Some(rel) }
        };
        let unique_hit = |abs_path: &str| FilePathResolution { path: to_workspace_relative(abs_path).unwrap_or_else(|| abs_path.to_string()), assumed: false };
        if exact_by_norm.len() == 1 {
            return Some(unique_hit(exact_by_norm.values().next().unwrap()));
        }
        if exact_by_norm.is_empty() && folded_by_norm.len() == 1 {
            return Some(unique_hit(folded_by_norm.values().next().unwrap()));
        }
        if base.is_empty() { return None; }
        Some(FilePathResolution { path: join_base_dir(&base, &rel), assumed: true })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_relative_and_turn_absolute_paths() {
        let assumed = create_cwd_assumed_resolver("/work/");
        assert_eq!(assumed("./a/b.ts"), Some(FilePathResolution { path: "/work/a/b.ts".into(), assumed: true }));
        assert_eq!(assumed("../b.ts"), None);
        assert_eq!(assumed(""), None);
        assert_eq!(create_cwd_assumed_resolver("")( "a"), None);
        let mut turn = ChatTurn::default();
        let mut tool = crate::packages::app_core::src::client::types::ToolCall::default();
        tool.status = "success".into();
        tool.arg = r#"{"path":"/work/src/lib.rs"}"#.into();
        turn.tools.push(tool);
        let resolve = create_chat_file_path_resolver(&turn, "/work");
        assert_eq!(resolve("src/lib.rs"), Some(FilePathResolution { path: "src/lib.rs".into(), assumed: false }));
        assert_eq!(resolve("other.ts"), Some(FilePathResolution { path: "/work/other.ts".into(), assumed: true }));
        assert_eq!(resolve("bad/../x"), None);
    }
}