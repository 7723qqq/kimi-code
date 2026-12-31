//! Port of `packages/app-components/src/chat/tool-calls/NotifyUserTool.vue` (82 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::lib::notify_user::parse_notify_user_args;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/NotifyUserTool.vue";
pub const TS_LINES: usize = 82;

pub const TS_FUNCTIONS: &[&str] = &["title", "expandable", "openStateKey", "resolvedOpen"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}

pub fn title(tool: &ToolCall) -> String {
    let update = parse_notify_user_args(&tool.arg);
    if update.title.is_empty() {
        tr_en("tools.notifyUser.posting")
    } else {
        update.title
    }
}

pub fn expandable(tool: &ToolCall) -> bool {
    !parse_notify_user_args(&tool.arg).message.is_empty()
}

pub fn open_state_key(tool_id: &str) -> String {
    format!("tool:{tool_id}:open")
}

pub fn resolved_open(user_choice: Option<bool>, is_latest: bool) -> bool {
    user_choice.unwrap_or(is_latest)
}

pub fn notify_user_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let update = parse_notify_user_args(&tool.arg);
    let label = title(tool);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text_strong).child(label));
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(head);
    if open && !update.message.is_empty() {
        root = root.child(div().text_size(px(12.)).text_color(th.text).child(update.message));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_notify_args_and_resolves_default_expansion() {
        let mut tool = ToolCall::default();
        tool.id = "n1".into();
        tool.arg = r#"{"title":"Done","message":"All green"}"#.into();
        assert_eq!(title(&tool), "Done");
        assert!(expandable(&tool));
        assert_eq!(open_state_key("n1"), "tool:n1:open");
        assert!(resolved_open(None, true));
        assert!(!resolved_open(Some(false), true));
    }
}
