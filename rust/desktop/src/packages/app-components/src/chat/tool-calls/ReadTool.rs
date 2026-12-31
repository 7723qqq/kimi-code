//! Port of `packages/app-components/src/chat/tool-calls/ReadTool.vue` (88 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    arg_file_path, num_value, parse_arg_record,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::lib::path_basename::path_basename;
use crate::packages::app_core::src::lib::read_output::parse_read_output;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/ReadTool.vue";
pub const TS_LINES: usize = 88;

pub const TS_FUNCTIONS: &[&str] = &[
    "startLine",
    "endLine",
    "range",
    "isMarkdownPath",
    "lineCount",
    "copyText",
    "canExpand",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn file_path(arg: &str) -> String {
    arg_file_path(parse_arg_record(arg).as_ref()).unwrap_or_default()
}

pub fn file_name(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        path_basename(path)
    }
}

pub fn start_line(arg: &str) -> Option<i64> {
    let d = parse_arg_record(arg)?;
    d.get("offset")
        .and_then(num_value)
        .or_else(|| d.get("line_start").and_then(num_value))
        .or_else(|| d.get("start_line").and_then(num_value))
        .map(|n| n as i64)
}

pub fn end_line(arg: &str) -> Option<i64> {
    let d = parse_arg_record(arg)?;
    let start = start_line(arg);
    let len = d
        .get("limit")
        .and_then(num_value)
        .or_else(|| d.get("length").and_then(num_value))
        .map(|n| n as i64);
    d.get("line_end")
        .and_then(num_value)
        .or_else(|| d.get("end_line").and_then(num_value))
        .map(|n| n as i64)
        .or_else(|| start.zip(len).map(|(s, l)| s + l))
}

pub fn range(arg: &str) -> String {
    match (start_line(arg), end_line(arg)) {
        (Some(s), Some(e)) => format!(":{s}-{e}"),
        (Some(s), None) => format!(":{s}"),
        _ => String::new(),
    }
}

pub fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

pub fn line_count(tool: &ToolCall) -> usize {
    if tool.status == "ok" {
        if let Some(parsed) = parse_read_output(&tool.output) {
            return parsed.contents.len();
        }
    }
    tool.output.len()
}

pub fn copy_text(tool: &ToolCall) -> String {
    if tool.status == "ok" {
        if let Some(parsed) = parse_read_output(&tool.output) {
            return parsed.contents.join("\n");
        }
    }
    tool.output.join("\n")
}

pub fn can_expand(tool: &ToolCall) -> bool {
    let parsed = tool.status == "ok" && parse_read_output(&tool.output).is_some();
    parsed || !tool.output.is_empty()
}

pub fn read_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let path = file_path(&tool.arg);
    let name = file_name(&path);
    let span = range(&tool.arg);
    let lines_n = line_count(tool);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(if name.is_empty() { "Read".to_string() } else { format!("{name}{span}") }),
        );
    if !path.is_empty() && path != name {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(th.faint).child(path.clone()));
    }
    if lines_n > 0 {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(format!("{lines_n}L")));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && can_expand(tool) {
        let content = copy_text(tool);
        let lines: Vec<String> = if content.is_empty() {
            Vec::new()
        } else {
            content.split('\n').map(str::to_string).collect()
        };
        let panel_props = super::ToolPanel::Props {
            title: if name.is_empty() { "Read".to_string() } else { name },
            meta: span,
            copyText: content,
            flush: true,
            scroll: true,
            compact: true,
        };
        root = root.child(super::ToolPanel::tool_panel_el(
            &panel_props,
            false,
            th,
            None,
            None,
            super::OutputPanel::output_panel_el(&lines, "", th).into_any_element(),
        ));
    }
    root
}

fn open_file(path: &str, start_line: Option<usize>, open: &mut dyn FnMut(&str, Option<usize>)) {
    if !path.is_empty() {
        open(path, start_line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_read_ranges_and_markdown_detection() {
        assert_eq!(range(r#"{"offset":10,"limit":20}"#), ":10-30");
        assert_eq!(range(r#"{"start_line":5}"#), ":5");
        assert_eq!(range(r#"{}"#), "");
        assert!(is_markdown_path("docs/guide.markdown"));
        assert!(!is_markdown_path("lib.rs"));
    }
}
