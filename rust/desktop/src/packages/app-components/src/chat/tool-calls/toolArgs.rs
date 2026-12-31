//! Port of packages/app-components/src/chat/tool-calls/toolArgs.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::lib::tool_text::parsePartialArg;
use serde_json::{Map, Value};

pub fn parse_arg_record(arg: &str) -> Option<Map<String, Value>> {
    parsePartialArg(arg)
}

fn looks_like_json(s: &str) -> bool {
    if s == "null" {
        return true;
    }
    if s.starts_with('{') {
        let rest = s[1..].trim_start();
        return rest.starts_with('"') || rest.starts_with('}') || rest.is_empty();
    }
    if s.starts_with('[') {
        let rest = s[1..].trim_start();
        return rest.is_empty()
            || rest.starts_with(']')
            || rest.starts_with('"')
            || rest.starts_with('{')
            || rest.starts_with('-')
            || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            || rest.starts_with("true")
            || rest.starts_with("false")
            || rest.starts_with("null");
    }
    if !(s.starts_with('[') || s.starts_with('{')) {
        return false;
    }
    serde_json::from_str::<Value>(s).is_ok()
}

pub fn arg_fallback_text(arg: &str) -> String {
    let stripped = arg.strip_prefix('·').map(|rest| rest.trim_start()).unwrap_or(arg).trim();
    let s = stripped.trim();
    if looks_like_json(s) {
        String::new()
    } else {
        s.to_string()
    }
}

pub fn str(v: &Value) -> Option<&str> {
    str_value(v)
}

pub fn num(v: &Value) -> Option<f64> {
    num_value(v)
}

pub fn str_value(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

pub fn num_value(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

pub fn arg_file_path(d: Option<&Map<String, Value>>) -> Option<String> {
    let d = d?;
    for key in ["path", "file_path", "filePath", "filename"] {
        if let Some(value) = d.get(key).and_then(|v| str_value(v)) {
            return Some(value.to_string());
        }
    }
    None
}

pub fn path_dirname(p: &str) -> String {
    let trimmed = p.trim_end_matches(['\\', '/']);
    match trimmed.rfind(['\\', '/']) {
        Some(idx) => trimmed[..idx].to_string(),
        None => String::new(),
    }
}

pub fn url_host(url: &str) -> String {
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority_end = after_scheme.find(['/', '?', '#']).unwrap_or(after_scheme.len());
    let host = after_scheme[..authority_end].rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    let tail = &after_scheme[authority_end..];
    let path_end = tail.find(['?', '#']).unwrap_or(tail.len());
    let seg = tail[..path_end].split('/').find(|s| !s.is_empty());
    match seg {
        Some(seg) if !host.is_empty() => format!("{}/{}", host, seg),
        _ => host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_args_and_fallbacks() {
        let record = parse_arg_record(r#"{"path":"src/a.ts","n":2}"#).unwrap();
        assert_eq!(arg_file_path(Some(&record)).as_deref(), Some("src/a.ts"));
        assert_eq!(num_value(&json!(2)), Some(2.0));
        assert_eq!(str_value(&json!("")), None);
        assert_eq!(arg_fallback_text("· plain args"), "plain args");
        assert_eq!(arg_fallback_text("{\"path\":\"a\"}"), "");
        assert_eq!(path_dirname("a/b/c.txt"), "a/b");
        assert_eq!(path_dirname("c"), "");
        assert_eq!(url_host("https://example.com/docs/x?q=1"), "example.com/docs");
        assert_eq!(url_host("https://example.com"), "example.com");
    }
}