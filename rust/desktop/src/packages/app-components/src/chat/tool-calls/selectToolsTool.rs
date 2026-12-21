//! Port of `packages/app-components/src/chat/tool-calls/selectToolsTool.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/selectToolsTool.ts";
pub const TS_LINES: usize = 62;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectToolsResult {
    pub loaded: Vec<String>,
    pub already_available: Vec<String>,
    pub unknown: Vec<String>,
    pub notes: Vec<String>,
}

pub fn parse_select_tools_names(arg: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(arg) else { return vec![]; };
    let Some(obj) = value.as_object() else { return vec![]; };
    let Some(names) = obj.get("names").and_then(Value::as_array) else { return vec![]; };
    if names.is_empty() || names.iter().any(|name| name.as_str().map(|s| s.is_empty()).unwrap_or(true)) {
        return vec![];
    }
    names.iter().filter_map(Value::as_str).map(str::to_string).collect()
}

fn parse_name_list(value: &str) -> Vec<String> {
    value.split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

pub fn parse_select_tools_result(text: &str) -> SelectToolsResult {
    let mut result = SelectToolsResult::default();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Loaded:") {
            result.loaded.extend(parse_name_list(rest));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Already available:") {
            result.already_available.extend(parse_name_list(rest));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Unknown tool:") {
            let rest = rest.trim();
            let token = rest.split_whitespace().next().unwrap_or("");
            let name = token.strip_suffix('.').unwrap_or(token);
            if !name.is_empty() {
                result.unknown.push(name.to_string());
            }
            if name.is_empty() || rest.len() > token.len() {
                result.notes.push(line.to_string());
            }
            continue;
        }
        result.notes.push(line.to_string());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_names_and_result_lines() {
        assert_eq!(parse_select_tools_names(r#"{"names":["a","b"]}"#), vec!["a", "b"]);
        assert!(parse_select_tools_names(r#"{"names":[]}"#).is_empty());
        assert!(parse_select_tools_names(r#"["a"]"#).is_empty());
        assert!(parse_select_tools_names(r#"{"names":["a",""]}"#).is_empty());
        assert!(parse_select_tools_names("not json").is_empty());
        let parsed = parse_select_tools_result("Loaded: a, b\nAlready available: c\nUnknown tool: d. extra note\nUnknown tool: e\nOther line\r\n");
        assert_eq!(parsed.loaded, vec!["a", "b"]);
        assert_eq!(parsed.already_available, vec!["c"]);
        assert_eq!(parsed.unknown, vec!["d", "e"]);
        assert_eq!(parsed.notes, vec!["Unknown tool: d. extra note", "Other line"]);
    }
}