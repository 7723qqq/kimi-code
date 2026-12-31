//! Port of `packages/app-components/src/chat/tool-calls/selectToolsTool.ts` and `SelectToolsTool.vue`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n::{t, tr_fmt_named, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/selectToolsTool.ts";
pub const VUE_SOURCE: &str = "packages/app-components/src/chat/tool-calls/SelectToolsTool.vue";
pub const TS_LINES: usize = 62;
pub const VUE_LINES: usize = 149;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectToolsResult {
    pub loaded: Vec<String>,
    pub already_available: Vec<String>,
    pub unknown: Vec<String>,
    pub notes: Vec<String>,
}

pub fn parse_select_tools_names(arg: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(arg) else { return vec![]; };
    let Some(obj) = value.as_object() else { return vec![]; };
    let Some(names) = obj.get("names").and_then(Value::as_array) else { return vec![]; };
    if names.is_empty() || names.iter().any(|name| name.as_str().map(|s| s.is_empty()).unwrap_or(true)) {
        return vec![];
    }
    names.iter().filter_map(Value::as_str).map(str::to_string).collect()
}

fn parse_name_list(value: &str) -> Vec<String> {
    value.split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

pub fn parse_select_tools_result(text: &str) -> SelectToolsResult {
    let mut result = SelectToolsResult::default();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Loaded:") {
            result.loaded.extend(parse_name_list(rest));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Already available:") {
            result.already_available.extend(parse_name_list(rest));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Unknown tool:") {
            let rest = rest.trim();
            let token = rest.split_whitespace().next().unwrap_or("");
            let name = token.strip_suffix('.').unwrap_or(token);
            if !name.is_empty() {
                result.unknown.push(name.to_string());
            }
            if name.is_empty() || rest.len() > token.len() {
                result.notes.push(line.to_string());
            }
            continue;
        }
        result.notes.push(line.to_string());
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectToolsDetailRow {
    pub key: &'static str,
    pub label: String,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectToolsViewModel {
    pub status: String,
    pub summary: String,
    pub requested: Vec<String>,
    pub details: Vec<SelectToolsDetailRow>,
    pub raw_lines: Vec<String>,
    pub can_expand: bool,
}

pub fn build_select_tools_view(tool: &ToolCall, locale: Locale) -> SelectToolsViewModel {
    let status = tool.status.clone();
    let requested = parse_select_tools_names(&tool.arg);
    let result = if status != "running" && !tool.resultText.is_empty() {
        Some(parse_select_tools_result(&tool.resultText))
    } else {
        None
    };
    let has_parsed = result.as_ref().is_some_and(|r| {
        !r.loaded.is_empty() || !r.already_available.is_empty() || !r.unknown.is_empty()
    });
    let loaded_set: std::collections::BTreeSet<&str> = result
        .as_ref()
        .map(|r| r.loaded.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let req_set: std::collections::BTreeSet<&str> = requested.iter().map(String::as_str).collect();
    let requested_matches_loaded = loaded_set == req_set;

    let summary = if status == "running" {
        if requested.is_empty() {
            t(locale, "tools.selectTools.loadingAny").to_string()
        } else {
            tr_fmt_named(
                locale,
                t(locale, "tools.selectTools.loading"),
                &[("count", requested.len().to_string())],
            )
        }
    } else {
        let mut parts = Vec::new();
        if let Some(r) = &result {
            if !r.loaded.is_empty() {
                parts.push(tr_fmt_named(
                    locale,
                    t(locale, "tools.selectTools.loaded"),
                    &[("count", r.loaded.len().to_string())],
                ));
            }
            if !r.already_available.is_empty() {
                parts.push(tr_fmt_named(
                    locale,
                    t(locale, "tools.selectTools.alreadyAvailable"),
                    &[("count", r.already_available.len().to_string())],
                ));
            }
            if !r.unknown.is_empty() {
                parts.push(tr_fmt_named(
                    locale,
                    t(locale, "tools.selectTools.unknown"),
                    &[("count", r.unknown.len().to_string())],
                ));
            }
        }
        if !parts.is_empty() {
            parts.join(" · ")
        } else if status == "error" {
            t(locale, "tools.selectTools.failure").to_string()
        } else if tool.resultText.trim().is_empty() && !tool.resultText.is_empty() {
            t(locale, "tools.selectTools.empty").to_string()
        } else {
            t(locale, "tools.selectTools.fallback").to_string()
        }
    };

    let mut details = Vec::new();
    let req_names = if requested_matches_loaded { Vec::new() } else { requested.clone() };
    if !req_names.is_empty() {
        details.push(SelectToolsDetailRow {
            key: "requested",
            label: t(locale, "tools.selectTools.field.requested").to_string(),
            names: req_names,
        });
    }
    if let Some(r) = &result {
        if !r.loaded.is_empty() {
            details.push(SelectToolsDetailRow {
                key: "loaded",
                label: t(locale, "tools.selectTools.field.loaded").to_string(),
                names: r.loaded.clone(),
            });
        }
        if !r.already_available.is_empty() {
            details.push(SelectToolsDetailRow {
                key: "alreadyAvailable",
                label: t(locale, "tools.selectTools.field.alreadyAvailable").to_string(),
                names: r.already_available.clone(),
            });
        }
        if !r.unknown.is_empty() {
            details.push(SelectToolsDetailRow {
                key: "unknown",
                label: t(locale, "tools.selectTools.field.unknown").to_string(),
                names: r.unknown.clone(),
            });
        }
    }

    let raw_lines = if status == "running" {
        Vec::new()
    } else if status != "error" && has_parsed {
        result.map(|r| r.notes).unwrap_or_default()
    } else {
        let text = if !tool.resultText.is_empty() {
            tool.resultText.clone()
        } else {
            tool.output.join("\n")
        };
        if text.is_empty() {
            Vec::new()
        } else {
            text.split('\n').map(str::to_string).collect()
        }
    };
    let can_expand = !details.is_empty() || !raw_lines.is_empty();
    SelectToolsViewModel {
        status,
        summary,
        requested,
        details,
        raw_lines,
        can_expand,
    }
}

pub fn select_tools_tool_el(
    tool: &ToolCall,
    open: bool,
    locale: Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let vm = build_select_tools_view(tool, locale);
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(div().text_size(px(12.)).text_color(th.text).child(vm.summary));
    if vm.status == "running" && !vm.requested.is_empty() {
        header = header.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(th.faint)
                .child(vm.requested.join(", ")),
        );
    }
    if let Some(btn) = toggle_btn {
        header = header.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(header);
    if open && vm.can_expand {
        let mut body = div()
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sunken)
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.));
        for row in vm.details {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(12.))
                    .text_size(px(12.))
                    .child(div().flex_none().text_color(th.faint).child(row.label))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(th.text)
                            .child(row.names.join("\n")),
                    ),
            );
        }
        if !vm.raw_lines.is_empty() {
            body = body.child(
                div()
                    .pt(px(4.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(vm.raw_lines.join("\n")),
            );
        }
        root = root.child(body);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_view_model_like_select_tools_vue() {
        let mut tool = ToolCall::default();
        tool.status = "ok".into();
        tool.arg = r#"{"names":["a","b"]}"#.into();
        tool.resultText = "Loaded: a\nAlready available: b\nNote".into();
        let vm = build_select_tools_view(&tool, Locale::En);
        assert!(vm.can_expand);
        assert_eq!(vm.details.len(), 3);
        assert_eq!(vm.raw_lines, vec!["Note".to_string()]);
    }

    #[core::prelude::v1::test]
    fn parses_names_and_result_lines() {
        assert_eq!(parse_select_tools_names(r#"{"names":["a","b"]}"#), vec!["a", "b"]);
        assert!(parse_select_tools_names(r#"{"names":[]}"#).is_empty());
        assert!(parse_select_tools_names(r#"["a"]"#).is_empty());
        assert!(parse_select_tools_names(r#"{"names":["a",""]}"#).is_empty());
        assert!(parse_select_tools_names("not json").is_empty());
        let parsed = parse_select_tools_result("Loaded: a, b\nAlready available: c\nUnknown tool: d. extra note\nUnknown tool: e\nOther line\r\n");
        assert_eq!(parsed.loaded, vec!["a", "b"]);
        assert_eq!(parsed.already_available, vec!["c"]);
        assert_eq!(parsed.unknown, vec!["d", "e"]);
        assert_eq!(parsed.notes, vec!["Unknown tool: d. extra note", "Other line"]);
    }
}