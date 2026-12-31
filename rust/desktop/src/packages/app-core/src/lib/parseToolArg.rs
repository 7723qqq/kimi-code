//! Port of `packages/app-core/src/lib/parseToolArg.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/app-core/src/lib/parseToolArg.ts";
pub const TS_LINES: usize = 9;

pub const TS_FUNCTIONS: &[&str] = &["parseToolArg"];

pub fn parse_tool_arg(arg: &str) -> Option<Map<String, Value>> {
    let trimmed = arg.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return None;
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_only_json_object_arguments() {
        let map = parse_tool_arg("  {\"query\":\"x\",\"limit\":2}  ").unwrap();
        assert_eq!(map.get("query").and_then(Value::as_str), Some("x"));
        assert!(parse_tool_arg("[]").is_none());
        assert!(parse_tool_arg("[1]").is_none());
        assert!(parse_tool_arg("\"text\"").is_none());
        assert!(parse_tool_arg("{broken").is_none());
        assert!(parse_tool_arg("{} trailing").is_none());
        assert!(parse_tool_arg("null").is_none());
        assert!(parse_tool_arg("").is_none());
    }
}
