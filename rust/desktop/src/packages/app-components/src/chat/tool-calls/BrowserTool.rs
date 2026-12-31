//! Port of `packages/app-components/src/chat/tool-calls/BrowserTool.vue` (56 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_tool_glyph, browser_tool_receipt, browser_tool_source_from_tool_call,
    BrowserToolGlyph,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/BrowserTool.vue";
pub const TS_LINES: usize = 56;

pub const TS_FUNCTIONS: &[&str] = &["glyph", "receiptId", "shouldShowReceiptThumb"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn glyph(tool: &ToolCall) -> BrowserToolGlyph {
    browser_tool_glyph(&browser_tool_source_from_tool_call(tool))
}

pub fn receipt_id(tool: &ToolCall) -> Option<String> {
    browser_tool_receipt(&browser_tool_source_from_tool_call(tool))
}

pub fn should_show_receipt_thumb(tool: &ToolCall, session_id: Option<&str>) -> bool {
    receipt_id(tool).is_some() && session_id.is_some_and(|id| !id.is_empty())
}

pub fn label_class(quiet: bool) -> &'static str {
    if quiet {
        "tl-chip"
    } else {
        "tl-name"
    }
}

pub fn detail_class(quiet: bool) -> &'static str {
    if quiet {
        "tl-faint"
    } else {
        "tl-dim"
    }
}

pub fn browser_tool_el(
    tool: &ToolCall,
    open: bool,
    session_id: Option<&str>,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let has_thumb = should_show_receipt_thumb(tool, session_id);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child("Browser"));
    let rid_opt = receipt_id(tool);
    if let Some(ref rid) = rid_opt {
        if has_thumb {
            head = head.child(super::browser::BrowserReceiptThumb::browser_receipt_thumb_el(
                rid,
                None,
                th,
            ));
        } else {
            head = head.child(
                div()
                    .flex_none()
                    .rounded(px(6.))
                    .bg(th.accent_soft)
                    .px(px(6.))
                    .py(px(1.))
                    .text_size(px(11.))
                    .text_color(th.accent)
                    .child(rid.clone()),
            );
        }
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if tool.status == "running" {
        let live_key = super::browserLive::BROWSER_LIVE_VIEW_KEY;
        root = root.child(
            super::browser::BrowserLiveEntry::browser_live_entry_el(
                true,
                &tool.name,
                rid_opt.as_deref().or(Some(live_key)),
                th,
            ),
        );
    }
    let output_text = if !tool.resultText.is_empty() {
        tool.resultText.clone()
    } else {
        tool.output.join("\n")
    };
    if open {
        let mut sections: Vec<(String, String)> = Vec::new();
        if !output_text.is_empty() {
            sections.push(("result".to_string(), output_text.clone()));
        }
        let arg_map = crate::packages::app_core::src::lib::parseToolArg::parse_tool_arg(&tool.arg);
        let parsed_val = if !output_text.is_empty() {
            serde_json::from_str::<Value>(&output_text).ok()
        } else {
            None
        };
        let url_str = parsed_val
            .as_ref()
            .and_then(|v| v.get("url").or_else(|| v.get("finalUrl")))
            .or_else(|| arg_map.as_ref().and_then(|m| m.get("url")))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(raw_url) = url_str {
            root = root.child(super::browser::BrowserUrl::browser_url_el(raw_url, false, th));
        }
        let facts: Vec<(String, String)> = vec![
            ("status".to_string(), tool.status.clone()),
        ];
        if let Some(ref rid) = rid_opt {
            root = root.child(super::browser::BrowserReceiptView::browser_receipt_view_el(
                if tool.status == "running" { "loading" } else { "ready" },
                rid,
                crate::packages::app_i18n::src::i18n::Locale::En,
                th,
            ));
        }
        if let Some(ref v) = parsed_val {
            if let Some(cols_arr) = v.get("columns").and_then(Value::as_array) {
                let columns: Vec<String> = cols_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                let rows: Vec<Vec<super::browser::BrowserTable::BrowserTableCell>> = v
                    .get("rows")
                    .and_then(Value::as_array)
                    .map(|ra| {
                        ra.iter()
                            .filter_map(Value::as_array)
                            .map(|row| {
                                row.iter()
                                    .map(|c| match c.as_str() {
                                        Some("") | None => super::browser::BrowserTable::BrowserTableCell::Empty,
                                        Some(s) => super::browser::BrowserTable::BrowserTableCell::Text(s.to_string()),
                                    })
                                    .collect()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                root = root.child(super::browser::BrowserTable::browser_table_el(
                    &columns,
                    &rows,
                    th,
                ));
            }
        }
        root = root
            .child(super::browser::BrowserFacts::browser_facts_el(&facts, "chips", th))
            .child(super::ToolDisclosure::tool_disclosure_el(
                &tool.status,
                true,
                true,
                crate::packages::app_i18n::src::i18n::Locale::En,
                th,
                None,
                div().text_size(px(12.)).text_color(th.muted).child(tool.name.clone()).into_any_element(),
                Some(
                    super::browser::BrowserFold::browser_fold_el(
                        &tool.name,
                        &tool.status,
                        true,
                        th,
                        Some(
                            super::browser::BrowserToolDetails::browser_tool_details_el(
                                tool.status == "running",
                                &sections,
                                th,
                            )
                            .into_any_element(),
                        ),
                    )
                    .into_any_element(),
                ),
            ));
        if let Some(ref rid) = rid_opt {
            if let Some(sid) = session_id.filter(|s| !s.is_empty()) {
                let mut frames = Vec::new();
                frames.push(super::browser::BrowserReceiptStrip::ReceiptFrame {
                    key: format!("{sid}:{rid}:0"),
                    session_id: sid.to_string(),
                    receipt_id: rid.clone(),
                    caption: super::browser::BrowserReceiptStrip::frame_caption(&tool.name, url_str),
                });
                if let Some(next_rid) = parsed_val
                    .as_ref()
                    .and_then(|v| v.get("prevReceiptId").or_else(|| v.get("previousReceiptId")))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    frames.push(super::browser::BrowserReceiptStrip::ReceiptFrame {
                        key: format!("{sid}:{next_rid}:1"),
                        session_id: sid.to_string(),
                        receipt_id: next_rid.to_string(),
                        caption: super::browser::BrowserReceiptStrip::frame_caption("prev", None),
                    });
                }
                if super::browser::BrowserReceiptStrip::should_show_strip(frames.len()) {
                    root = root.child(super::browser::BrowserReceiptStrip::browser_receipt_strip_el(&frames, th));
                }
            }
        }
        if let Some(ref v) = parsed_val {
            if let (Some(w), Some(h)) = (
                v.get("width").and_then(Value::as_f64),
                v.get("height").and_then(Value::as_f64),
            ) {
                let mark_count = v
                    .get("marks")
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0);
                root = root.child(super::browser::BrowserShot::browser_shot_el(
                    &tool.name,
                    w,
                    h,
                    mark_count,
                    th,
                ));
            }
            if let Some(pages_arr) = v.get("sources").and_then(Value::as_array) {
                let pages: Vec<super::browserActivity::BrowserVisitedPage> = pages_arr
                    .iter()
                    .filter_map(|p| {
                        let url = p.get("url").and_then(Value::as_str)?.to_string();
                        let title_opt = p.get("title").and_then(Value::as_str).filter(|s| !s.is_empty());
                        let label = title_opt
                            .or_else(|| p.get("label").and_then(Value::as_str).filter(|s| !s.is_empty()))
                            .unwrap_or(&url)
                            .to_string();
                        let titled = title_opt.is_some()
                            || p.get("titled").and_then(Value::as_bool).unwrap_or(false);
                        let read = p.get("read").and_then(Value::as_bool).unwrap_or(false);
                        let visits = p.get("visits").and_then(Value::as_f64).unwrap_or(1.0);
                        Some(super::browserActivity::BrowserVisitedPage {
                            url,
                            label,
                            titled,
                            read,
                            visits,
                        })
                    })
                    .collect();
                if super::browser::BrowserSources::is_visible(pages.len(), 0) {
                    let groups = vec![super::browser::BrowserSources::BrowserSourceGroup {
                        key: "pages".to_string(),
                        title: "Sources".to_string(),
                        pages,
                    }];
                    root = root.child(super::browser::BrowserSources::browser_sources_el(&groups, true, th));
                }
            }
            if let Some(attempts_val) = v.get("retryCount").and_then(Value::as_u64) {
                if attempts_val > 0 {
                    let attempts: Vec<crate::packages::app_components::src::chatTurnRendering::ActivityItem> =
                        (0..attempts_val as usize)
                            .map(|i| crate::packages::app_components::src::chatTurnRendering::ActivityItem::Tool {
                                tool: tool.clone(),
                                source_index: i as i64,
                                debug: None,
                            })
                            .collect();
                    root = root.child(super::browser::BrowserRetryRun::browser_retry_run_el(&attempts, false, th));
                }
            }
        }
        if !output_text.is_empty() {
            let parsed = parsed_val
                .unwrap_or_else(|| Value::String(output_text));
            root = root.child(super::browser::BrowserValueView::browser_value_view_el(
                &parsed,
                th,
            ));
        }
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_browser_glyph_and_receipt_thumb_visibility() {
        let tool = ToolCall::default();
        assert_eq!(receipt_id(&tool), None);
        assert!(!should_show_receipt_thumb(&tool, Some("s1")));
        assert_eq!(label_class(true), "tl-chip");
        assert_eq!(label_class(false), "tl-name");
    }
}
