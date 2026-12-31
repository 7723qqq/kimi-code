//! Port of `packages/app-components/src/chat/tool-calls/WebFetchTool.vue` (42 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    parse_arg_record, str_value, url_host,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/WebFetchTool.vue";
pub const TS_LINES: usize = 42;

pub const TS_FUNCTIONS: &[&str] = &["url", "host", "showMarkdown"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn url(arg: &str) -> String {
    let Some(d) = parse_arg_record(arg) else {
        return String::new();
    };
    d.get("url")
        .and_then(str_value)
        .or_else(|| d.get("uri").and_then(str_value))
        .unwrap_or("")
        .to_string()
}

pub fn host(arg: &str) -> String {
    let u = url(arg);
    if u.is_empty() {
        String::new()
    } else {
        url_host(&u)
    }
}

pub fn show_markdown(status: &str, has_output: bool) -> bool {
    status == "ok" && has_output
}

pub fn web_fetch_tool_el(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let target_host = host(&tool.arg);
    let target_url = url(&tool.arg);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child("Fetch"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(th.accent)
                .child(if !target_host.is_empty() { target_host } else { target_url }),
        );
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && show_markdown(&tool.status, !tool.output.is_empty()) {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_fetch_url_host_and_markdown_flag() {
        let arg = r#"{"url":"https://docs.example.com/guide"}"#;
        assert_eq!(url(arg), "https://docs.example.com/guide");
        assert!(!host(arg).is_empty());
        assert!(show_markdown("ok", true));
        assert!(!show_markdown("running", true));
    }
}
