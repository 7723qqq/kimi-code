//! Port of `packages/app-components/src/chat/tool-calls/GoalTool.vue` (52 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::goal_tool_output::{
    goal_visible_output, GOAL_TOOL_CREATE,
};
use crate::packages::app_core::src::lib::normalize_tool_name::normalizeToolName;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/GoalTool.vue";
pub const TS_LINES: usize = 52;

pub const TS_FUNCTIONS: &[&str] = &["showsActiveChip", "visibleOutput"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn shows_active_chip(tool_name: &str, status: &str) -> bool {
    normalizeToolName(tool_name) == GOAL_TOOL_CREATE && status == "ok"
}

pub fn visible_output(tool_name: &str, lines: &[String]) -> Vec<String> {
    goal_visible_output(lines, &normalizeToolName(tool_name))
}

pub fn goal_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let active = shows_active_chip(&tool.name, &tool.status);
    let visible = visible_output(&tool.name, &tool.output);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(tool.name.clone()));
    if active {
        head = head.child(
            div()
                .flex_none()
                .rounded(px(6.))
                .bg(th.accent_soft)
                .px(px(6.))
                .py(px(1.))
                .text_size(px(11.))
                .text_color(th.accent)
                .child("active"),
        );
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !visible.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&visible, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn shows_active_chip_only_on_successful_create() {
        assert!(shows_active_chip("CreateGoal", "ok"));
        assert!(!shows_active_chip("CreateGoal", "error"));
        assert!(!shows_active_chip("UpdateGoal", "ok"));
        let lines = vec!["updated".into(), "".into(), "extra".into()];
        assert_eq!(visible_output("UpdateGoal", &lines), vec!["updated"]);
    }
}
