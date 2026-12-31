//! Port of `packages/app-components/src/chat/tool-calls/AdvisorTool.vue` (105 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chatTurnRendering::iso_ms;
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::lib::format_duration::format_duration_default;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/AdvisorTool.vue";
pub const TS_LINES: usize = 105;

pub const TS_FUNCTIONS: &[&str] = &["status", "title", "text", "expandable", "elapsedLabel"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn status(tool_status: &str) -> &'static str {
    match tool_status {
        "error" | "cancelled" => "error",
        "ok" => "ok",
        _ => "running",
    }
}

pub fn title(tool_status: &str) -> String {
    match status(tool_status) {
        "running" => tr_en("tools.advisor.consulting"),
        "error" => tr_en("tools.advisor.failed"),
        _ => tr_en("tools.advisor.consulted"),
    }
}

pub fn text(tool: &ToolCall) -> String {
    let output_text = tool.output.join("\n");
    if !output_text.is_empty() {
        output_text
    } else {
        tool.resultText.clone()
    }
}

pub fn expandable(tool: &ToolCall) -> bool {
    !text(tool).is_empty()
}

pub fn elapsed_label(tool: &ToolCall, now_ms: f64, locale: &str) -> String {
    if status(&tool.status) != "running" {
        return tool.timing.clone();
    }
    if tool.startedAt.is_empty() {
        return String::new();
    }
    let Some(start_ms) = iso_ms(Some(tool.startedAt.as_str())) else {
        return String::new();
    };
    if !start_ms.is_finite() {
        return String::new();
    }
    format_duration_default((now_ms - start_ms).max(0.0), locale)
}

pub fn advisor_tool_el(
    tool: &ToolCall,
    open: bool,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let st = status(&tool.status);
    let label = title(&tool.status);
    let body_text = text(tool);
    let status_color = match st {
        "error" => th.danger,
        "running" => th.warning,
        _ => th.text,
    };
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(status_color).child(label));
    if !tool.timing.is_empty() {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(tool.timing.clone()));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && !body_text.is_empty() {
        let lines: Vec<String> = body_text.split('\n').map(str::to_string).collect();
        root = root.child(super::OutputPanel::output_panel_el(&lines, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_advisor_status_text_and_elapsed_duration() {
        assert_eq!(status("cancelled"), "error");
        assert_eq!(status("ok"), "ok");
        assert_eq!(status("pending"), "running");

        let mut tool = ToolCall::default();
        tool.status = "running".into();
        tool.startedAt = "2026-01-01T00:00:00.000Z".into();
        tool.resultText = "advice".into();
        assert!(expandable(&tool));
        assert!(!elapsed_label(&tool, 1_767_225_605_000.0, "en").is_empty());
        tool.status = "ok".into();
        tool.timing = "2s".into();
        assert_eq!(elapsed_label(&tool, 0.0, "en"), "2s");
    }
}
