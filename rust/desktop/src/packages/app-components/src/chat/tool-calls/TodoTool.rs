//! Port of `packages/app-components/src/chat/tool-calls/TodoTool.vue` (138 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::StatusGlyph::StatusGlyphStatus;
use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/TodoTool.vue";
pub const TS_LINES: usize = 138;

pub const TS_FUNCTIONS: &[&str] = &["parseTodos", "doneCount", "currentTodo", "glyphStatus"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodoToolItem {
    pub title: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn parse_todos(arg: &str) -> Vec<TodoToolItem> {
    let Some(d) = parse_arg_record(arg) else {
        return Vec::new();
    };
    let items = d
        .get("todos")
        .and_then(Value::as_array)
        .or_else(|| d.get("items").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for raw in items {
        let Some(rec) = raw.as_object() else {
            continue;
        };
        let Some(title) = rec
            .get("title")
            .and_then(str_value)
            .or_else(|| rec.get("content").and_then(str_value))
            .or_else(|| rec.get("activeForm").and_then(str_value))
            .or_else(|| rec.get("text").and_then(str_value))
        else {
            continue;
        };
        let s = rec.get("status").and_then(str_value).unwrap_or("pending");
        let status = match s {
            "in_progress" => "in_progress",
            "done" | "completed" => "done",
            _ => "pending",
        };
        out.push(TodoToolItem { title: title.to_string(), status: status.to_string() });
    }
    out
}

pub fn done_count(todos: &[TodoToolItem]) -> usize {
    todos.iter().filter(|td| td.status == "done").count()
}

pub fn current_todo(todos: &[TodoToolItem]) -> Option<&TodoToolItem> {
    todos.iter().find(|td| td.status == "in_progress")
}

pub fn glyph_status(status: &str) -> StatusGlyphStatus {
    match status {
        "in_progress" => StatusGlyphStatus::Run,
        "done" => StatusGlyphStatus::Done,
        _ => StatusGlyphStatus::Pending,
    }
}

pub fn todo_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let todos = parse_todos(&tool.arg);
    let done = done_count(&todos);
    let current = current_todo(&todos).map(|t| t.title.clone()).unwrap_or_default();
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(format!("Todo {done}/{}", todos.len())));
    if !current.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(current));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !todos.is_empty() {
        let mut body = div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sunken)
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.));
        for item in todos {
            let (mark, color) = match item.status.as_str() {
                "done" => ("✓", th.success),
                "in_progress" => ("◎", th.accent),
                _ => ("○", th.faint),
            };
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .child(div().flex_none().text_color(color).child(mark))
                    .child(div().flex_1().min_w_0().text_color(if item.status == "done" { th.faint } else { th.text }).child(item.title)),
            );
        }
        root = root.child(body);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_todo_variants_and_maps_status_glyphs() {
        let arg = r#"{"todos":[{"content":"A","status":"completed"},{"activeForm":"B","status":"in_progress"},{"text":"C"}]}"#;
        let todos = parse_todos(arg);
        assert_eq!(todos.len(), 3);
        assert_eq!(done_count(&todos), 1);
        assert_eq!(current_todo(&todos).map(|t| t.title.as_str()), Some("B"));
        assert_eq!(glyph_status("in_progress"), StatusGlyphStatus::Run);
        assert_eq!(glyph_status("done"), StatusGlyphStatus::Done);
        assert_eq!(glyph_status("pending"), StatusGlyphStatus::Pending);
    }
}
