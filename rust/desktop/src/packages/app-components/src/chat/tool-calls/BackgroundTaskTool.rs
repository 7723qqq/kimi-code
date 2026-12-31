//! Port of `packages/app-components/src/chat/tool-calls/BackgroundTaskTool.vue` (156 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::packages::app_core::src::lib::parse_task_tool_result::{
    parseTaskListResult, parseTaskOutputResult, parseTaskStopResult, TaskFields,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/BackgroundTaskTool.vue";
pub const TS_LINES: usize = 156;

pub const TS_FUNCTIONS: &[&str] = &["glyph", "taskId", "activeOnly", "subject", "detailKeys"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const DETAIL_FIELDS: &[&str] = &[
    "status",
    "kind",
    "command",
    "pid",
    "exit_code",
    "subagent_type",
    "model",
    "reason",
    "stop_reason",
    "output_path",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn translated(key: &str, fallback: &str, t: &impl Fn(&str) -> String) -> String {
    let value = t(key);
    if value.is_empty() || value == key {
        fallback.to_string()
    } else {
        value
    }
}

pub fn kind_text(kind: &str, t: &impl Fn(&str) -> String) -> String {
    translated(&format!("tasks.kind.{kind}"), kind, t)
}

pub fn status_text(status: &str, t: &impl Fn(&str) -> String) -> String {
    translated(&format!("tasks.status.{status}"), status, t)
}

pub fn glyph(tool_name: &str) -> &'static str {
    match normalizeToolName(tool_name).as_str() {
        "tasklist" => "list",
        "taskstop" => "stop",
        _ => "file-text",
    }
}

pub fn task_id(arg: &str) -> String {
    parse_arg_record(arg)
        .and_then(|d| d.get("task_id").and_then(str_value).map(str::to_string))
        .unwrap_or_default()
}

pub fn active_only(arg: &str) -> bool {
    parse_arg_record(arg)
        .and_then(|d| d.get("active_only").and_then(Value::as_bool))
        != Some(false)
}

pub fn parsed_fields(tool_name: &str, status: &str, output: &[String]) -> Option<TaskFields> {
    if status != "ok" {
        return None;
    }
    match normalizeToolName(tool_name).as_str() {
        "taskoutput" => parseTaskOutputResult(Some(output)).map(|r| r.fields),
        "taskstop" => parseTaskStopResult(Some(output)),
        _ => None,
    }
}

pub fn list_count(tool_name: &str, status: &str, output: &[String]) -> Option<f64> {
    if status != "ok" || normalizeToolName(tool_name) != "tasklist" {
        return None;
    }
    parseTaskListResult(Some(output)).map(|r| r.count)
}

/// `subject`: prefers `description` from parsed task fields, else `task_id`.
pub fn subject(arg: &str, fields: Option<&TaskFields>) -> String {
    if let Some(desc) = fields
        .and_then(|f| f.get("description"))
        .map(String::as_str)
        .filter(|s| !s.is_empty())
    {
        return desc.to_string();
    }
    task_id(arg)
}

/// `detailKeys`: returns the subset of `DETAIL_FIELDS` present and non-empty in `fields`.
pub fn detail_keys(fields: Option<&TaskFields>) -> Vec<&'static str> {
    let Some(fields) = fields else {
        return Vec::new();
    };
    DETAIL_FIELDS
        .iter()
        .copied()
        .filter(|key| fields.get(*key).is_some_and(|s| !s.is_empty()))
        .collect()
}

pub fn background_task_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let tid = task_id(&tool.arg);
    let count = list_count(&tool.name, &tool.status, &tool.output);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(tool.name.clone()));
    if !tid.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(tid));
    }
    if let Some(c) = count {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(format!("{c}")));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !tool.output.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_glyphs_and_parses_task_args() {
        assert_eq!(glyph("TaskList"), "list");
        assert_eq!(glyph("TaskStop"), "stop");
        assert_eq!(glyph("TaskOutput"), "file-text");
        assert_eq!(task_id(r#"{"task_id":"bg-1"}"#), "bg-1");
        assert!(active_only(r#"{}"#));
        assert!(!active_only(r#"{"active_only":false}"#));
    }
}
