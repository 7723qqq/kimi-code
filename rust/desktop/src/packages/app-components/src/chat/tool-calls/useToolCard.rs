//! Port of `packages/app-components/src/chat/tool-calls/useToolCard.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{arg_fallback_text, parse_arg_record};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::contracts::Translator;
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::packages::app_core::src::lib::tool_text::{toolLabel, toolSummary};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/useToolCard.ts";
pub const TS_LINES: usize = 62;

#[derive(Clone, Debug, Default)]
pub struct ToolCardProps {
    pub tool: ToolCall,
    pub mobile: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct ToolCardModel {
    pub status: crate::packages::app_core::src::client::types::ToolStatus,
    pub kind: String,
    pub args: Option<Map<String, Value>>,
    pub arg_text: String,
    pub tool_name_label: String,
    pub label: String,
    pub summary: String,
    pub summary_full: String,
    pub has_output: bool,
}

pub fn use_tool_card(props: &ToolCardProps, t: &Translator<'_>) -> ToolCardModel {
    let tool = &props.tool;
    let args = parse_arg_record(&tool.arg);
    let arg_text = arg_fallback_text(&tool.arg);
    ToolCardModel {
        status: tool.status.clone(),
        kind: normalizeToolName(&tool.name),
        args,
        arg_text,
        tool_name_label: toolLabel(t, &tool.name, None),
        label: toolLabel(t, &tool.name, Some(&tool.arg)),
        summary: toolSummary(t, &tool.name, &tool.arg, false),
        summary_full: toolSummary(t, &tool.name, &tool.arg, true),
        has_output: !tool.output.is_empty(),
    }
}

fn expansion_history() -> &'static Mutex<HashMap<String, bool>> {
    static HISTORY: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    HISTORY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn use_history_state_bool(key: &str, initial: bool) -> bool {
    let mut history = expansion_history().lock().unwrap();
    *history.entry(key.to_string()).or_insert(initial)
}

pub fn set_history_state_bool(key: &str, value: bool) {
    expansion_history().lock().unwrap().insert(key.to_string(), value);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCardExpansion {
    pub open: bool,
    pub key: String,
}

pub fn use_tool_card_expansion(props: &ToolCardProps, can_expand: bool) -> ToolCardExpansion {
    let key = format!("tool:{}:open", props.tool.id);
    let initial = props.tool.defaultExpanded && can_expand;
    let mut open = use_history_state_bool(&key, initial);
    if props.tool.defaultExpanded && can_expand && !open {
        open = true;
        set_history_state_bool(&key, true);
    }
    ToolCardExpansion { open, key }
}

pub fn reset_tool_card_history() {
    expansion_history().lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::ToolCall;

    fn tr(key: &str, _: Option<&Map<String, Value>>) -> String { key.to_string() }

    #[core::prelude::v1::test]
    fn computes_fields_and_expansion_state() {
        reset_tool_card_history();
        let mut tool = ToolCall::default();
        tool.id = "t1".into();
        tool.name = "shell".into();
        tool.arg = r#"{"command":"ls"}"#.into();
        tool.output = vec!["ok".into()];
        tool.defaultExpanded = true;
        let props = ToolCardProps { tool: tool.clone(), mobile: None };
        let card = use_tool_card(&props, &tr);
        assert_eq!(card.kind, "bash");
        assert!(card.args.is_some());
        assert!(card.has_output);
        let exp = use_tool_card_expansion(&props, true);
        assert!(exp.open);
        assert_eq!(exp.key, "tool:t1:open");
        tool.defaultExpanded = false;
        tool.output.clear();
        let props2 = ToolCardProps { tool, mobile: None };
        let card2 = use_tool_card(&props2, &tr);
        assert!(!card2.has_output);
        assert!(use_tool_card_expansion(&props2, true).open);
    }
}