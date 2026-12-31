//! Port of `packages/app-components/src/chat/tool-calls/SkillTool.vue` (47 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/SkillTool.vue";
pub const TS_LINES: usize = 47;

pub const TS_FUNCTIONS: &[&str] = &["skillName", "skillArgs", "showOutput", "canExpand"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn skill_name(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("skill")
        .and_then(str_value)
        .or_else(|| d.get("name").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn skill_args(arg: &str) -> String {
    parse_arg_record(arg)
        .and_then(|d| d.get("args").and_then(str_value).map(str::to_string))
        .unwrap_or_default()
}

pub fn show_output(status: &str, has_output: bool) -> bool {
    status == "error" && has_output
}

pub fn can_expand(
    arg: &str,
    status: &str,
    has_output: bool,
    summary: &str,
    summary_full: &str,
) -> bool {
    !skill_args(arg).is_empty() || show_output(status, has_output) || summary_full != summary
}

pub fn skill_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let name = skill_name(&tool.arg);
    let args = skill_args(&tool.arg);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(if name.is_empty() { "Skill".to_string() } else { name }));
    if !args.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(th.faint).child(args.clone()));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && show_output(&tool.status, !tool.output.is_empty()) {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_skill_name_args_and_error_output_visibility() {
        let arg = r#"{"skill":"code-review","args":"--strict"}"#;
        assert_eq!(skill_name(arg), "code-review");
        assert_eq!(skill_args(arg), "--strict");
        assert!(show_output("error", true));
        assert!(!show_output("ok", true));
        assert!(can_expand(arg, "ok", false, "s", "s"));
    }
}
