//! Port of `packages/app-components/src/chat/tool-calls/EditTool.vue` (160 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    arg_fallback_text, arg_file_path, parse_arg_record, path_dirname,
};
use crate::packages::app_core::src::client::diff_lines::{diff_stats, DiffViewLine, DiffViewLineKind};
use crate::packages::app_core::src::client::tool_diff::{
    build_edit_diff_lines, build_write_content,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::packages::app_core::src::lib::path_basename::path_basename;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/EditTool.vue";
pub const TS_LINES: usize = 160;

pub const TS_FUNCTIONS: &[&str] = &[
    "isWrite",
    "isMarkdownWrite",
    "diffLineText",
    "copyText",
    "canExpand",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn is_write(tool_name: &str) -> bool {
    normalizeToolName(tool_name) == "write"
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

pub fn dir_name(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        path_dirname(path)
    }
}

pub fn path_text(arg: &str) -> String {
    let p = file_path(arg);
    if !p.is_empty() {
        p
    } else {
        arg_fallback_text(arg)
    }
}

pub fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

pub fn diff_line_text(line: &DiffViewLine) -> String {
    let prefix = match line.kind {
        DiffViewLineKind::Add => "+",
        DiffViewLineKind::Del => "-",
        DiffViewLineKind::Context => " ",
        DiffViewLineKind::Hunk => "",
    };
    format!("{prefix}{}", line.text)
}

pub fn edit_stats(tool: &ToolCall) -> (usize, usize) {
    if tool.status == "error" {
        return (0, 0);
    }
    let Some(lines) = build_edit_diff_lines(&tool.name, &tool.arg) else {
        return (0, 0);
    };
    let stats = diff_stats(&lines);
    (stats.added, stats.removed)
}

pub fn copy_text(tool: &ToolCall) -> String {
    if tool.status != "error" {
        if let Some(lines) = build_edit_diff_lines(&tool.name, &tool.arg) {
            return lines.iter().map(diff_line_text).collect::<Vec<_>>().join("\n");
        }
        if let Some(write) = build_write_content(&tool.name, &tool.arg) {
            return write.content;
        }
    }
    tool.output.join("\n")
}

pub fn can_expand(tool: &ToolCall) -> bool {
    let show_diff = tool.status != "error" && build_edit_diff_lines(&tool.name, &tool.arg).is_some();
    let show_content =
        tool.status != "error" && build_write_content(&tool.name, &tool.arg).is_some();
    show_diff || show_content || !tool.output.is_empty()
}

pub fn edit_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let path = path_text(&tool.arg);
    let name = file_name(&path);
    let dir = dir_name(&path);
    let (added, removed) = edit_stats(tool);
    let verb = if is_write(&tool.name) { "Write" } else { "Edit" };
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(verb))
        .child(div().flex_none().text_size(px(12.)).text_color(th.text_strong).child(if name.is_empty() { path.clone() } else { name }));
    if !dir.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(th.faint).child(dir));
    }
    if added > 0 {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.success).child(format!("+{added}")));
    }
    if removed > 0 {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.danger).child(format!("-{removed}")));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && can_expand(tool) {
        let mut body = div().flex().flex_col().gap(px(2.));
        if tool.status != "error" {
            if let Some(lines) = build_edit_diff_lines(&tool.name, &tool.arg) {
                for line in lines {
                    let (fg, bg) = match line.kind {
                        DiffViewLineKind::Add => (th.success, th.success_soft),
                        DiffViewLineKind::Del => (th.danger, th.danger_soft),
                        DiffViewLineKind::Hunk => (th.accent, th.accent_soft),
                        DiffViewLineKind::Context => (th.text, th.sunken),
                    };
                    body = body.child(
                        div()
                            .px(px(8.))
                            .py(px(1.))
                            .bg(bg)
                            .text_size(px(11.))
                            .text_color(fg)
                            .child(diff_line_text(&line)),
                    );
                }
            } else if let Some(write) = build_write_content(&tool.name, &tool.arg) {
                let lines: Vec<String> = write.content.split('\n').map(str::to_string).collect();
                body = body.child(super::OutputPanel::output_panel_el(&lines, "", th));
            } else {
                body = body.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
            }
        } else {
            body = body.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
        }
        let panel_props = super::ToolPanel::Props {
            title: path,
            meta: if added > 0 || removed > 0 { format!("+{added} -{removed}") } else { String::new() },
            copyText: copy_text(tool),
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
            body.into_any_element(),
        ));
    }
    root
}

/// `isMarkdownWrite`: true when a write payload targets a `.md` or `.markdown` file.
pub fn is_markdown_write(has_write_content: bool, write_path: Option<&str>, fallback_path: &str) -> bool {
    if !has_write_content {
        return false;
    }
    let target = write_path.unwrap_or(fallback_path).to_ascii_lowercase();
    target.ends_with(".md") || target.ends_with(".markdown")
}

fn open_file(path: &str, open: &mut dyn FnMut(&str)) {
    if !path.is_empty() {
        open(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn handles_write_edit_markdown_detection_and_diff_prefixes() {
        assert!(is_write("Write"));
        assert!(!is_write("Edit"));
        assert!(is_markdown_path("README.MD"));
        assert!(!is_markdown_path("main.rs"));
        assert_eq!(dir_name("src/lib/a.rs"), "src/lib");
        let add = DiffViewLine::add("let x = 1;", Some(1));
        assert_eq!(diff_line_text(&add), "+let x = 1;");
    }
}
