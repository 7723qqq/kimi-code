//! Port of packages/app-markdown/src/lib/taskListSpacing.ts.
//!
//! The TS hook registers a markdown-it core rule that trims one leading space
//! (or NBSP) from the text token following a checkbox input. The Rust twin
//! exposes the same pure transform and tracks configured parser ids.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "packages/app-markdown/src/lib/taskListSpacing.ts";

static CONFIGURED: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn configured() -> &'static Mutex<Vec<String>> {
    CONFIGURED.get_or_init(|| Mutex::new(Vec::new()))
}

/// Mirrors `configureTaskListSpacing(md)` idempotency guard.
pub fn configure_task_list_spacing(parser_id: &str) -> bool {
    let mut guard = configured().lock().unwrap();
    if guard.iter().any(|id| id == parser_id) {
        return false;
    }
    guard.push(parser_id.to_string());
    true
}

/// The markdown-it rule body: when an inline token's first child is
/// `checkbox_input`, strip one leading space/NBSP from its first `text` child.
pub fn apply_task_list_spacing_to_tokens(tokens: &mut [Value]) -> usize {
    let mut changed = 0;
    for token in tokens.iter_mut() {
        if token.get("type").and_then(|v| v.as_str()) != Some("inline") {
            continue;
        }
        let Some(children) = token.get_mut("children").and_then(|v| v.as_array_mut()) else {
            continue;
        };
        if children.first().and_then(|c| c.get("type")).and_then(|v| v.as_str()) != Some("checkbox_input") {
            continue;
        }
        if let Some(text) = children
            .iter_mut()
            .find(|c| c.get("type").and_then(|v| v.as_str()) == Some("text"))
        {
            let Some(content) = text.get("content").and_then(|v| v.as_str()) else {
                continue;
            };
            let stripped = content
                .strip_prefix(' ')
                .or_else(|| content.strip_prefix('\u{00a0}'))
                .unwrap_or(content);
            if stripped.len() != content.len() {
                text["content"] = json!(stripped);
                changed += 1;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::json;

    #[core::prelude::v1::test]
    fn strips_one_leading_space_after_checkbox() {
        let mut tokens = vec![json!({
            "type": "inline",
            "children": [
                {"type": "checkbox_input"},
                {"type": "text", "content": "  task"},
            ]
        })];
        assert_eq!(apply_task_list_spacing_to_tokens(&mut tokens), 1);
        assert_eq!(tokens[0]["children"][1]["content"], " task");
        let mut nbsp = vec![json!({
            "type": "inline",
            "children": [{"type": "checkbox_input"}, {"type": "text", "content": "\u{a0}x"}]
        })];
        assert_eq!(apply_task_list_spacing_to_tokens(&mut nbsp), 1);
        assert_eq!(nbsp[0]["children"][1]["content"], "x");
    }

    #[core::prelude::v1::test]
    fn ignores_non_task_tokens_and_is_idempotent_per_parser() {
        let mut tokens = vec![json!({"type": "inline", "children": [{"type": "text", "content": " x"}]})];
        assert_eq!(apply_task_list_spacing_to_tokens(&mut tokens), 0);
        let id = format!("md-{}", uuid_v4_string());
        assert!(configure_task_list_spacing(&id));
        assert!(!configure_task_list_spacing(&id));
    }
}