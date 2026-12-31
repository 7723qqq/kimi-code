//! Port of `packages/app-components/src/chat/tool-calls/GlobTool.vue` (93 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/GlobTool.vue";
pub const TS_LINES: usize = 93;

pub const TS_FUNCTIONS: &[&str] = &["isGlob", "pattern", "dir", "files"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn is_glob(tool_name: &str) -> bool {
    normalizeToolName(tool_name) == "glob"
}

pub fn pattern(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("pattern")
        .and_then(str_value)
        .or_else(|| d.get("glob").and_then(str_value))
        .or_else(|| d.get("query").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn dir(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("path")
        .and_then(str_value)
        .or_else(|| d.get("dir").and_then(str_value))
        .or_else(|| d.get("directory").and_then(str_value))
        .or_else(|| d.get("cwd").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn files(output: &[String]) -> Vec<String> {
    output.iter().filter(|l| !l.trim().is_empty()).cloned().collect()
}

pub fn glob_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let pat = pattern(&tool.arg);
    let base = dir(&tool.arg);
    let list = files(&tool.output);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(if is_glob(&tool.name) { "Glob" } else { "List" }))
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(if pat.is_empty() { base.clone() } else { pat }));
    if !list.is_empty() {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(format!("{}", list.len())));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !list.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&list, "", th));
    }
    root
}

fn open_path(path: &str, open_file: &mut dyn FnMut(&str)) {
    let p = path.trim();
    if !p.is_empty() {
        open_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_glob_pattern_dir_and_non_empty_files() {
        assert!(is_glob("Glob"));
        assert!(!is_glob("ls"));
        assert_eq!(pattern(r#"{"glob":"**/*.rs"}"#), "**/*.rs");
        assert_eq!(dir(r#"{"directory":"src"}"#), "src");
        assert_eq!(files(&["a.rs".into(), "  ".into(), "b.rs".into()]), vec!["a.rs", "b.rs"]);
    }
}
