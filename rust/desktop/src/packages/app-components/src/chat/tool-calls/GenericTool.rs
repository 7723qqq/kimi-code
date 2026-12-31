//! Port of `packages/app-components/src/chat/tool-calls/GenericTool.vue` (112 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::client::types::ToolCall;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/GenericTool.vue";
pub const TS_LINES: usize = 112;

pub const TS_FUNCTIONS: &[&str] = &["hasMedia", "outputLines", "canExpand"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn has_media(tool: &ToolCall) -> bool {
    tool.status == "ok" && !tool.media.kind.is_empty()
}

pub fn output_lines(tool: &ToolCall) -> Option<Vec<String>> {
    if !has_media(tool) {
        return Some(tool.output.clone());
    }
    let trimmed = tool.resultText.trim_end();
    (!trimmed.is_empty()).then(|| trimmed.split('\n').map(str::to_string).collect())
}

pub fn can_expand(
    has_output: bool,
    has_media: bool,
    has_arg_fields: bool,
    summary: &str,
    summary_full: &str,
) -> bool {
    has_output || has_media || has_arg_fields || (!summary_full.is_empty() && summary_full != summary)
}

pub fn generic_tool_el(
    tool: &ToolCall,
    open: bool,
    locale: crate::packages::app_i18n::src::i18n::Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let lines = output_lines(tool).unwrap_or_default();
    let media = has_media(tool);
    let summary = if !tool.name.is_empty() { tool.name.clone() } else { "Tool".to_string() };
    let expandable = can_expand(!lines.is_empty(), media, !tool.arg.trim().is_empty(), &summary, &summary);
    let body = if open && expandable {
        let mut inner = div().flex().flex_col().gap(px(6.));
        if !tool.arg.trim().is_empty() {
            inner = inner.child(
                div()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(tool.arg.clone()),
            );
        }
        if !lines.is_empty() {
            inner = inner.child(super::OutputPanel::output_panel_el(&lines, "", th));
        }
        Some(inner.into_any_element())
    } else {
        None
    };
    let status_color = match tool.status.as_str() {
        "error" => th.danger,
        "running" => th.warning,
        _ => th.faint,
    };
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(summary));
    if shows_status(&tool.status) {
        head = head.child(div().text_size(px(11.)).text_color(status_color).child(tool.status.clone()));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    } else if expandable {
        head = head.child(
            div()
                .text_size(px(11.))
                .text_color(th.faint)
                .child(super::ToolDisclosure::chevron_label_for(open, locale)),
        );
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if let Some(b) = body {
        root = root.child(b);
    }
    root
}

fn shows_status(status: &str) -> bool {
    status != "ok" && !status.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_media_output_lines_and_expandability() {
        let mut tool = ToolCall::default();
        tool.status = "ok".into();
        tool.output = vec!["raw".into()];
        assert!(!has_media(&tool));
        assert_eq!(output_lines(&tool), Some(vec!["raw".into()]));

        tool.media.kind = "image".into();
        tool.resultText = "line1\nline2  ".into();
        assert!(has_media(&tool));
        assert_eq!(output_lines(&tool), Some(vec!["line1".into(), "line2".into()]));
        assert!(can_expand(false, false, false, "short", "short more"));
        assert!(!can_expand(false, false, false, "same", "same"));
    }
}
