//! Port of `packages/app-components/src/chat/tool-calls/browserRetries.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use serde_json::Value;

use crate::packages::app_components::src::chat::tool_calls::browserPages::browser_page_key;
use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_tool_data, browser_tool_source_from_tool_call, is_browser_tool, BrowserToolContext,
    BrowserToolSource,
};
use crate::packages::app_components::src::chatTurnRendering::ActivityItem;
use crate::packages::app_core::src::client::types::ToolCall;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserRetries.ts";
pub const TS_LINES: usize = 160;

pub const TS_FUNCTIONS: &[&str] = &["foldBrowserRetries"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserRetryItem", "interface"),
    ("ActivityRunItem", "type"),
    ("BrowserRetryFold", "interface"),
    ("foldBrowserRetries", "function"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRetryItem {
    pub kind: String,
    pub tool: ToolCall,
    pub attempts: Vec<ActivityItem>,
    pub retries: f64,
    pub source_index: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActivityRunItem {
    Item(ActivityItem),
    Retry(BrowserRetryItem),
}

#[derive(Clone, Debug, Default)]
pub struct BrowserRetryFold {
    pub items: Vec<ActivityRunItem>,
    pub recovered: HashSet<usize>,
}

const RECOVERABLE: &[&str] = &[
    "TAB_NOT_ACTIVE",
    "STALE_ELEMENT",
    "STALE_SNAPSHOT",
    "SNAPSHOT_EXPIRED",
    "ELEMENT_NOT_INTERACTABLE",
    "PAGE_NOT_READY",
    "INVALID_REQUEST",
];

const BRIDGES: &[&str] = &[
    "browser.get_state",
    "browser.activate_tab",
    "browser.activate_panel",
    "tab.get_state",
    "tab.wait_for_load",
    "page.wait_for",
    "page.elements.snapshot",
    "page.visual.snapshot",
    "page.element.scroll_into_view",
];

const INVALID_REQUEST_PREFIX: &str = "Invalid kimi.browser/1.0.0 request";

const SNAPSHOT_FAILURES: &[&str] = &["STALE_SNAPSHOT", "SNAPSHOT_EXPIRED"];

const POSITIONS: &[(&str, &[&str])] = &[
    ("page.visual.click", &["x", "y"]),
    ("page.visual.click_if_interactive", &["x", "y"]),
    ("page.visual.hover", &["x", "y"]),
    ("page.visual.scroll", &["x", "y"]),
    ("page.visual.drag", &["from", "to"]),
    ("page.visual.crop", &["region"]),
];

const INCIDENTAL: &[&str] = &[
    "protocol", "operation", "tabId", "snapshotId", "ref", "url", "cursor", "timeoutMs",
    "stableForMs", "maxChars", "limit",
];

fn record(value: Option<&Value>) -> Option<&serde_json::Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn js_number(value: &serde_json::Number) -> String {
    if let Some(int) = value.as_i64() {
        return int.to_string();
    }
    if let Some(uint) = value.as_u64() {
        return uint.to_string();
    }
    let n = value.as_f64().unwrap_or(0.0);
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e21 {
        return format!("{:.0}", n);
    }
    let text = n.to_string();
    text
}

fn js_json_primitive(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(true) => "true".to_string(),
        Value::Bool(false) => "false".to_string(),
        Value::Number(n) => js_number(n),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
        _ => "null".to_string(),
    }
}

fn js_stringify(value: &Value) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(js_stringify).collect::<Vec<_>>().join(",")
        ),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| {
                let ua: Vec<u16> = a.encode_utf16().collect();
                let ub: Vec<u16> = b.encode_utf16().collect();
                ua.cmp(&ub)
            });
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string()),
                        js_stringify(&map[key])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        other => js_json_primitive(other),
    }
}

fn stable(value: Option<&Value>) -> String {
    match value {
        None => "null".to_string(),
        Some(Value::Array(items)) => format!(
            "[{}]",
            items.iter().map(|item| stable(Some(item))).collect::<Vec<_>>().join(",")
        ),
        Some(Value::Object(map)) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| {
                let ua: Vec<u16> = a.encode_utf16().collect();
                let ub: Vec<u16> = b.encode_utf16().collect();
                ua.cmp(&ub)
            });
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string()),
                        stable(map.get(key))
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Some(other) => js_json_primitive(other),
    }
}

fn intent(args: &serde_json::Map<String, Value>, positions: &[&str]) -> String {
    let mut map = serde_json::Map::new();
    for (key, value) in args {
        if INCIDENTAL.contains(&key.as_str()) || positions.contains(&key.as_str()) {
            continue;
        }
        map.insert(key.clone(), value.clone());
    }
    stable(Some(&Value::Object(map)))
}

fn str_field<'a>(map: Option<&'a serde_json::Map<String, Value>>, key: &str) -> Option<&'a str> {
    map.and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn recoverable_code(tool: &ToolCall) -> Option<String> {
    if !is_browser_tool(&tool.name) {
        return None;
    }
    let source = browser_tool_source_from_tool_call(tool);
    let data = browser_tool_data(&source);
    let args = data.args.as_ref()?.as_object()?;
    let result = data.result.as_ref().and_then(Value::as_object);
    let code = if result.and_then(|r| r.get("ok")) == Some(&Value::Bool(false)) {
        str_field(result.and_then(|r| r.get("error")).and_then(Value::as_object), "code")
            .map(str::to_string)
    } else if tool.status == "error"
        && data.result.is_none()
        && tool.output.join("\n").trim_start().starts_with(INVALID_REQUEST_PREFIX)
    {
        Some("INVALID_REQUEST".to_string())
    } else {
        None
    };
    code.filter(|c| RECOVERABLE.contains(&c.as_str()))
}

fn succeeded(tool: &ToolCall) -> bool {
    is_browser_tool(&tool.name)
        && tool.status == "ok"
        && browser_tool_data(&browser_tool_source_from_tool_call(tool))
            .result
            .as_ref()
            .and_then(|r| r.get("ok"))
            == Some(&Value::Bool(true))
}

fn same_intent(
    failed: &ToolCall,
    retry: &ToolCall,
    code: &str,
    loose: bool,
    context_of: &dyn Fn(&ToolCall) -> Option<BrowserToolContext>,
) -> bool {
    if failed.agentId != retry.agentId {
        return false;
    }
    let failed_source = browser_tool_source_from_tool_call(failed);
    let retry_source = browser_tool_source_from_tool_call(retry);
    let a = browser_tool_data(&failed_source).args.and_then(|v| v.as_object().cloned());
    let b = browser_tool_data(&retry_source).args.and_then(|v| v.as_object().cloned());
    let (Some(a), Some(b)) = (a.as_ref(), b.as_ref()) else {
        return false;
    };
    let operation = match str_field(Some(a), "operation") {
        Some(op) => op,
        None => return false,
    };
    if str_field(Some(b), "operation") != Some(operation) {
        return false;
    }
    let tab_a = str_field(Some(a), "tabId");
    let tab_b = str_field(Some(b), "tabId");
    if let (Some(tab_a), Some(tab_b)) = (tab_a, tab_b) {
        if tab_a != tab_b {
            return false;
        }
    }
    if loose {
        return true;
    }
    if operation.starts_with("page.element.") {
        let name = context_of(failed).and_then(|ctx| ctx.element);
        if name.is_none() || name != context_of(retry).and_then(|ctx| ctx.element) {
            return false;
        }
    }
    if operation == "tab.navigate" || operation == "browser.create_tab" {
        let url_a = browser_page_key(a.get("url").unwrap_or(&Value::Null))
            .or_else(|| str_field(Some(a), "url").map(str::to_string));
        let url_b = browser_page_key(b.get("url").unwrap_or(&Value::Null))
            .or_else(|| str_field(Some(b), "url").map(str::to_string));
        if url_a != url_b {
            return false;
        }
    }
    if operation == "tab.search" || operation == "browser.create_tab" {
        let query_a = str_field(Some(a), "query").map(|s| s.trim());
        let query_b = str_field(Some(b), "query").map(|s| s.trim());
        if query_a != query_b {
            return false;
        }
    }
    let positions: &[&str] = POSITIONS
        .iter()
        .find(|(op, _)| *op == operation)
        .map(|(_, positions)| *positions)
        .unwrap_or(&[]);
    if intent(a, positions) != intent(b, positions) {
        return false;
    }
    if positions.is_empty() {
        return true;
    }
    if str_field(Some(a), "snapshotId") == str_field(Some(b), "snapshotId") {
        return positions
            .iter()
            .all(|key| stable(a.get(*key)) == stable(b.get(*key)));
    }
    SNAPSHOT_FAILURES.contains(&code)
}

fn bridge(failed: &ToolCall, tool: &ToolCall) -> bool {
    if failed.agentId != tool.agentId || !succeeded(tool) {
        return false;
    }
    let tool_source = browser_tool_source_from_tool_call(tool);
    let tool_data = browser_tool_data(&tool_source);
    let operation = tool_data
        .args
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|args| str_field(Some(args), "operation"))
        .unwrap_or("");
    if !BRIDGES.contains(&operation) {
        return false;
    }
    let tab = tool_data
        .args
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|args| str_field(Some(args), "tabId"));
    let failed_source = browser_tool_source_from_tool_call(failed);
    let failed_data = browser_tool_data(&failed_source);
    let failed_tab = failed_data
        .args
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|args| str_field(Some(args), "tabId"));
    tab.is_none() || tab == failed_tab
}

fn item_tool(item: &ActivityItem) -> Option<&ToolCall> {
    match item {
        ActivityItem::Tool { tool, .. } => Some(tool),
        ActivityItem::Thinking { .. } => None,
    }
}

pub fn fold_browser_retries(
    items: &[ActivityItem],
    context_of: &dyn Fn(&ToolCall) -> Option<BrowserToolContext>,
) -> BrowserRetryFold {
    let mut folded: Vec<ActivityRunItem> = Vec::new();
    let mut recovered: HashSet<usize> = HashSet::new();
    let mut index = 0usize;
    while index < items.len() {
        let item = &items[index];
        let code = match item {
            ActivityItem::Tool { tool, .. } => recoverable_code(tool),
            _ => None,
        };
        let Some(code) = code else {
            folded.push(ActivityRunItem::Item(item.clone()));
            index += 1;
            continue;
        };
        let ActivityItem::Tool { tool: failed_tool, .. } = item else {
            folded.push(ActivityRunItem::Item(item.clone()));
            index += 1;
            continue;
        };
        let mut attempts: Vec<ToolCall> = vec![failed_tool.clone()];
        let mut attempt_indices: Vec<usize> = vec![index];
        let mut end: Option<usize> = None;
        let mut next = index + 1;
        while next < items.len() {
            let candidate = &items[next];
            if matches!(candidate, ActivityItem::Thinking { .. }) {
                next += 1;
                continue;
            }
            let Some(tool) = item_tool(candidate) else {
                break;
            };
            let retry_code = recoverable_code(tool);
            let loose = code == "INVALID_REQUEST"
                || retry_code.as_deref() == Some("INVALID_REQUEST");
            if succeeded(tool)
                && same_intent(failed_tool, tool, &code, code == "INVALID_REQUEST", context_of)
            {
                end = Some(next);
                break;
            }
            if retry_code.is_some() && same_intent(failed_tool, tool, &code, loose, context_of) {
                attempts.push(tool.clone());
                attempt_indices.push(next);
                next += 1;
                continue;
            }
            if !bridge(failed_tool, tool) {
                break;
            }
            next += 1;
        }
        let last = end.and_then(|e| items.get(e));
        let Some(ActivityItem::Tool { tool: last_tool, source_index: last_source_index, .. }) = last else {
            folded.push(ActivityRunItem::Item(item.clone()));
            index += 1;
            continue;
        };
        for attempt_index in attempt_indices {
            recovered.insert(attempt_index);
        }
        let retries = attempts.len() as f64;
        let attempts_items = items[index..=end.unwrap()].to_vec();
        folded.push(ActivityRunItem::Retry(BrowserRetryItem {
            kind: "browser-retry".to_string(),
            tool: last_tool.clone(),
            attempts: attempts_items,
            retries,
            source_index: *last_source_index,
        }));
        index = end.unwrap() + 1;
    }
    BrowserRetryFold { items: folded, recovered }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BROWSER_PROTOCOL;
    use serde_json::json;

    fn tool(op: &str, extra: Value, result: Value, status: &str, id: &str) -> ToolCall {
        let mut args = serde_json::Map::new();
        args.insert("protocol".into(), json!(BROWSER_PROTOCOL));
        args.insert("operation".into(), json!(op));
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                args.insert(k, v);
            }
        }
        ToolCall {
            id: id.into(),
            name: "mcp__desktop_browser__run".into(),
            arg: Value::Object(args).to_string(),
            status: status.into(),
            output: vec![result.to_string()],
            ..Default::default()
        }
    }

    fn item(tool: ToolCall, source_index: i64) -> ActivityItem {
        ActivityItem::Tool {
            tool,
            source_index,
            debug: None,
        }
    }

    #[test]
    fn folds_snapshot_retry_chain_with_bridge() {
        let failed = tool(
            "page.visual.click",
            json!({"tabId": "t1", "snapshotId": "s1", "x": 10, "y": 20}),
            json!({"ok": false, "error": {"code": "STALE_SNAPSHOT"}}),
            "ok",
            "1",
        );
        let bridge_tool = tool(
            "page.visual.snapshot",
            json!({"tabId": "t1"}),
            json!({"ok": true, "visual": {"snapshotId": "s2"}}),
            "ok",
            "2",
        );
        let retry = tool(
            "page.visual.click",
            json!({"tabId": "t1", "snapshotId": "s2", "x": 10, "y": 20}),
            json!({"ok": true, "click": {"outcome": "clicked"}}),
            "ok",
            "3",
        );
        let items = vec![
            item(failed.clone(), 0),
            ActivityItem::Thinking {
                thinking: "retry".into(),
                started_at: None,
                duration_ms: None,
                source_index: 1,
                debug: None,
            },
            item(bridge_tool, 2),
            item(retry.clone(), 3),
        ];
        let folded = fold_browser_retries(&items, &|_| None);
        assert_eq!(folded.items.len(), 1);
        match &folded.items[0] {
            ActivityRunItem::Retry(retry_item) => {
                assert_eq!(retry_item.kind, "browser-retry");
                assert_eq!(retry_item.tool.id, "3");
                assert_eq!(retry_item.retries, 1.0);
                assert_eq!(retry_item.source_index, 3);
                assert_eq!(retry_item.attempts.len(), 4);
            }
            _ => panic!("expected retry fold"),
        }
        assert_eq!(folded.recovered, HashSet::from([0usize]));
    }

    #[test]
    fn recovers_invalid_request_through_attempt() {
        let failed = tool(
            "tab.navigate",
            json!({"tabId": "t1", "url": "https://a.test/"}),
            json!({"ok": false, "error": {"code": "INVALID_REQUEST"}}),
            "ok",
            "1",
        );
        let retry = tool(
            "tab.navigate",
            json!({"tabId": "t1", "url": "https://a.test"}),
            json!({"ok": true, "tab": {"tabId": "t1", "url": "https://a.test", "title": "A"}}),
            "ok",
            "2",
        );
        let items = vec![item(failed, 0), item(retry.clone(), 1)];
        let folded = fold_browser_retries(&items, &|_| None);
        assert_eq!(folded.items.len(), 1);
        match &folded.items[0] {
            ActivityRunItem::Retry(r) => {
                assert_eq!(r.retries, 1.0);
                assert_eq!(r.attempts.len(), 2);
            }
            _ => panic!("expected fold"),
        }
        assert_eq!(folded.recovered, HashSet::from([0usize]));
    }

    #[test]
    fn leaves_unrelated_tools_untouched() {
        let ok = tool(
            "page.visual.click",
            json!({"tabId": "t1", "x": 1, "y": 2}),
            json!({"ok": true, "click": {"outcome": "clicked"}}),
            "ok",
            "1",
        );
        let items = vec![item(ok, 0)];
        let folded = fold_browser_retries(&items, &|_| None);
        assert_eq!(folded.items.len(), 1);
        assert!(matches!(folded.items[0], ActivityRunItem::Item(_)));
    }
}