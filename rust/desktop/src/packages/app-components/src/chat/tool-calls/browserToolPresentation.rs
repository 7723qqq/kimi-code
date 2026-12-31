//! Port of `packages/app-components/src/chat/tool-calls/browserToolPresentation.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use crate::packages::app_components::src::chat::tool_calls::browserPages::{
    browser_page_key, BrowserPageTracker,
};
use crate::packages::app_components::src::chat::tool_calls::tool_args::{
    num_value, parse_arg_record, str_value, url_host,
};
use crate::packages::app_core::src::lib::normalize_tool_name::BROWSER_TOOL_NAME;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browserToolPresentation.ts";
pub const TS_LINES: usize = 375;

pub const TS_FUNCTIONS: &[&str] = &[
    "isBrowserTool",
    "browserToolData",
    "browserToolReceipt",
    "browserToolFailed",
    "browserToolTab",
    "browserToolClickName",
    "browserToolContexts",
    "browserToolAction",
    "browserToolGlyph",
    "browserToolPresentation",
    "browserApprovalPresentation",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserToolShot", "interface"),
    ("BrowserToolContext", "interface"),
    ("BrowserToolData", "interface"),
    ("BrowserToolSource", "type"),
    ("Translate", "type"),
    ("isBrowserTool", "function"),
    ("browserToolData", "function"),
    ("browserToolReceipt", "function"),
    ("browserToolFailed", "function"),
    ("browserToolTab", "function"),
    ("browserToolClickName", "function"),
    ("browserToolContexts", "function"),
    ("browserToolAction", "function"),
    ("browserToolGlyph", "function"),
    ("browserToolPresentation", "function"),
    ("browserApprovalPresentation", "function"),
];

pub const BROWSER_PROTOCOL: &str = "kimi.browser/1.0.0";
pub const BROWSER_RECEIPT_ID_PATTERN: &str = "^r-[0-9a-f]{12}$";
pub const DATA_CACHE_LIMIT: usize = 512;

pub fn browser_receipt_id_is_valid(receipt: &str) -> bool {
    let bytes = receipt.as_bytes();
    bytes.len() == 14
        && receipt.starts_with("r-")
        && bytes[2..].iter().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserToolShot {
    pub media: Value,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserToolContext {
    pub session_id: Option<String>,
    pub element: Option<String>,
    pub page: Option<String>,
    pub url: Option<String>,
    pub address: Option<String>,
    pub title: Option<String>,
    pub previous_tab: Option<Value>,
    pub shot: Option<BrowserToolShot>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserToolData {
    pub args: Option<Value>,
    pub result: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserToolSource {
    pub id: Option<String>,
    pub name: Option<String>,
    pub arg: String,
    pub output: Option<Vec<String>>,
    pub result_text: Option<String>,
    pub status: Option<String>,
    pub agent_id: Option<String>,
    pub media: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTurnSource {
    pub session_id: Option<String>,
    pub tools: Vec<BrowserToolSource>,
}

pub trait Translate {
    fn t(&self, key: &str, params: Option<&Value>) -> String;
}

impl<F> Translate for F
where
    F: Fn(&str, Option<&Value>) -> String,
{
    fn t(&self, key: &str, params: Option<&Value>) -> String {
        self(key, params)
    }
}

pub struct SimpleTranslator {
    pub prefix: String,
}

impl Translate for SimpleTranslator {
    fn t(&self, key: &str, params: Option<&Value>) -> String {
        match params {
            None => format!("{}{key}", self.prefix),
            Some(params) => format!("{}{key}{}", self.prefix, params),
        }
    }
}

pub fn browser_tool_source_from_tool_call(
    tool: &crate::packages::app_core::src::client::types::ToolCall,
) -> BrowserToolSource {
    let media = if tool.media.kind.is_empty()
        && tool.media.url.is_empty()
        && tool.media.path.is_empty()
        && tool.media.name.is_empty()
        && tool.media.mimeType.is_empty()
        && tool.media.fileId.is_empty()
        && tool.media.sessionId.is_empty()
    {
        None
    } else {
        Some(json!({
            "kind": tool.media.kind,
            "url": tool.media.url,
            "path": tool.media.path,
            "name": tool.media.name,
            "mimeType": tool.media.mimeType,
            "bytes": tool.media.bytes,
            "dimensions": tool.media.dimensions,
            "fileId": tool.media.fileId,
            "sessionId": tool.media.sessionId,
        }))
    };
    BrowserToolSource {
        id: Some(tool.id.clone()),
        name: Some(tool.name.clone()),
        arg: tool.arg.clone(),
        output: Some(tool.output.clone()),
        result_text: if tool.resultText.is_empty() {
            None
        } else {
            Some(tool.resultText.clone())
        },
        status: Some(tool.status.clone()),
        agent_id: if tool.agentId.is_empty() {
            None
        } else {
            Some(tool.agentId.clone())
        },
        media,
    }
}

pub fn is_browser_tool(name: &str) -> bool {
    name == BROWSER_TOOL_NAME
}

fn record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn text(value: Option<&Value>) -> String {
    match value.and_then(Value::as_str) {
        Some(raw) => {
            let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            slice_utf16(&collapsed, 160)
        }
        None => String::new(),
    }
}

fn slice_utf16(value: &str, limit: usize) -> String {
    let mut units = 0usize;
    let mut out = String::new();
    for ch in value.chars() {
        let len = ch.len_utf16();
        if units + len > limit {
            break;
        }
        units += len;
        out.push(ch);
    }
    out
}

fn leading_json_record(source: &str) -> Option<Value> {
    let input = source.trim_start();
    if !input.starts_with('{') {
        return None;
    }
    let bytes = input.as_bytes();
    let mut depth = 0i64;
    let mut quoted = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i];
        if quoted {
            if ch == b'\\' {
                i += 2;
                continue;
            } else if ch == b'"' {
                quoted = false;
            }
        } else if ch == b'"' {
            quoted = true;
        } else if ch == b'{' || ch == b'[' {
            depth += 1;
        } else if ch == b'}' || ch == b']' {
            depth -= 1;
            if depth == 0 {
                let piece = &input[..=i];
                return parse_arg_record(piece).map(Value::Object);
            }
            if depth < 0 {
                return None;
            }
        }
        i += 1;
    }
    None
}

fn parse_browser_tool_result(text_value: Option<&str>) -> Option<Value> {
    let text_value = text_value?;
    for line in text_value.split('\n') {
        if let Some(parsed) = leading_json_record(line) {
            if record(Some(&parsed)).and_then(|r| r.get("ok")).is_some_and(Value::is_boolean) {
                return Some(parsed);
            }
        }
    }
    if let Some(parsed) = leading_json_record(text_value) {
        if record(Some(&parsed)).and_then(|r| r.get("ok")).is_some_and(Value::is_boolean) {
            return Some(parsed);
        }
    }
    let decoded = decode_toon(text_value)?;
    record(Some(&decoded))
        .and_then(|r| r.get("ok"))
        .is_some_and(Value::is_boolean)
        .then_some(decoded)
}

pub fn browser_tool_data(tool: &BrowserToolSource) -> BrowserToolData {
    let args = parse_arg_record(&tool.arg).and_then(|record| {
        let protocol_ok = record
            .get("protocol")
            .and_then(Value::as_str)
            .is_some_and(|value| value == BROWSER_PROTOCOL);
        protocol_ok.then_some(Value::Object(record))
    });
    let fallback_text = tool
        .result_text
        .clone()
        .or_else(|| tool.output.as_ref().map(|lines| lines.join("\n")));
    let result = parse_browser_tool_result(fallback_text.as_deref());
    BrowserToolData { args, result }
}

pub fn browser_tool_receipt(tool: &BrowserToolSource) -> Option<String> {
    let data = browser_tool_data(tool);
    let receipt = data.result.as_ref()?.get("receipt")?.as_str()?;
    browser_receipt_id_is_valid(receipt).then(|| receipt.to_string())
}

pub fn browser_tool_failed(tool: &BrowserToolSource) -> bool {
    let status_error = tool.status.as_deref() == Some("error");
    let is_browser = tool.name.as_deref().is_some_and(is_browser_tool);
    let ok_false = is_browser
        && browser_tool_data(tool)
            .result
            .as_ref()
            .and_then(|result| result.get("ok"))
            .is_some_and(|ok| ok == &Value::Bool(false));
    status_error || ok_false
}

pub fn browser_tool_tab(tool: &BrowserToolSource) -> Option<String> {
    let data = browser_tool_data(tool);
    let from_result = record(data.result.as_ref())
        .and_then(|r| r.get("tab"))
        .and_then(Value::as_object)
        .and_then(|tab| tab.get("tabId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    from_result.or_else(|| {
        record(data.args.as_ref())
            .and_then(|r| r.get("tabId"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn page_name(value: Option<&Value>) -> String {
    let Some(page) = record(value) else { return String::new(); };
    let title = text(page.get("title"));
    if !title.is_empty() {
        return title;
    }
    match page.get("url").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(url) => text(Some(&json!(url_host(url)))),
        None => String::new(),
    }
}

pub fn browser_tool_click_name(result: Option<&Value>) -> Option<String> {
    let click = record(record(result).and_then(|r| r.get("click")))?;
    if click.get("outcome").and_then(Value::as_str) != Some("clicked") {
        return None;
    }
    let name = text(record(click.get("target")).and_then(|t| t.get("name")));
    (!name.is_empty()).then_some(name)
}

fn nonempty_option(value: Option<&str>) -> Option<String> {
    value.filter(|s| !s.is_empty()).map(str::to_string)
}

fn js_string(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

fn key_with(scope: &[Value], tail: Vec<Value>) -> String {
    let mut parts = scope.to_vec();
    parts.extend(tail);
    js_string(&Value::Array(parts))
}

pub struct BrowserToolContexts {
    pub entries: Vec<(usize, usize, BrowserToolContext)>,
}

impl BrowserToolContexts {
    pub fn get(&self, turn_index: usize, tool_index: usize) -> Option<&BrowserToolContext> {
        self.entries
            .iter()
            .find(|(t, i, _)| *t == turn_index && *i == tool_index)
            .map(|(_, _, context)| context)
    }
}

fn value_or_null(map: Option<&Map<String, Value>>, key: &str) -> Value {
    map.and_then(|m| m.get(key)).cloned().unwrap_or(Value::Null)
}

pub fn browser_tool_contexts(turns: &[BrowserTurnSource]) -> BrowserToolContexts {
    let mut entries = Vec::new();
    let mut elements: HashMap<String, String> = HashMap::new();
    let mut pages: HashMap<String, String> = HashMap::new();
    let mut urls: HashMap<String, String> = HashMap::new();
    let mut addresses: HashMap<String, String> = HashMap::new();
    let mut trackers: HashMap<String, BrowserPageTracker> = HashMap::new();
    let mut tab_states: HashMap<String, Value> = HashMap::new();
    let mut shots: HashMap<String, BrowserToolShot> = HashMap::new();

    for (turn_index, turn) in turns.iter().enumerate() {
        for (tool_index, tool) in turn.tools.iter().enumerate() {
            if !tool.name.as_deref().is_some_and(is_browser_tool) {
                continue;
            }
            let data = browser_tool_data(tool);
            let Some(args_value) = data.args.as_ref() else { continue; };
            let args = args_value.as_object().cloned().unwrap_or_default();
            let session = turn.session_id.clone().unwrap_or_default();
            let agent = tool.agent_id.clone().unwrap_or_else(|| "main".to_string());
            let scope = vec![json!(session), json!(agent)];
            let scope_key = js_string(&Value::Array(scope.clone()));
            let tracker = trackers.entry(scope_key).or_default();
            let page_key = |tab_id: &Value| key_with(&scope, vec![tab_id.clone()]);
            let element_key = |snapshot_id: &Value, reference: &Value| {
                key_with(
                    &scope,
                    vec![
                        value_or_null(Some(&args), "tabId"),
                        snapshot_id.clone(),
                        reference.clone(),
                    ],
                )
            };
            let maybe_args_tab = value_or_null(Some(&args), "tabId");
            let maybe_args_snapshot = value_or_null(Some(&args), "snapshotId");
            let maybe_args_ref = value_or_null(Some(&args), "ref");
            let element_name = elements.get(&element_key(&maybe_args_snapshot, &maybe_args_ref)).cloned();
            let previous_tab = tab_states.get(&page_key(&maybe_args_tab)).cloned();
            let succeeded = tool.status.as_deref() == Some("ok")
                && record(data.result.as_ref()).and_then(|r| r.get("ok")) == Some(&Value::Bool(true));
            let tab = if succeeded {
                record(record(data.result.as_ref()).and_then(|r| r.get("tab"))).cloned()
            } else {
                None
            };

            let mut remember = |entry: Option<&Map<String, Value>>, via: Option<&str>| {
                let Some(entry) = entry else { return; };
                let Some(tab_id) = entry.get("tabId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                    return;
                };
                let tab_id = tab_id.to_string();
                let url = browser_page_key(entry.get("url").unwrap_or(&Value::Null));
                if let Some(url) = url.as_deref() {
                    let title = entry.get("title").and_then(Value::as_str);
                    tracker.observe(&tab_id, url, title, via);
                }
                let pkey = page_key(&json!(tab_id));
                match &url {
                    None => {
                        urls.remove(&pkey);
                        addresses.remove(&pkey);
                    }
                    Some(url) => {
                        urls.insert(pkey.clone(), url.clone());
                        let address = nonempty_option(entry.get("url").and_then(Value::as_str))
                            .unwrap_or_else(|| url.clone());
                        addresses.insert(pkey.clone(), address);
                    }
                }
                let page_label = match &url {
                    None => page_name(Some(&Value::Object(entry.clone()))),
                    Some(url) => tracker
                        .label(url)
                        .map(str::to_string)
                        .unwrap_or_else(|| text(Some(&json!(url_host(url))))),
                };
                pages.insert(pkey.clone(), page_label);
                tab_states.insert(pkey, Value::Object(entry.clone()));
            };

            let operation = args.get("operation").and_then(Value::as_str).unwrap_or("");
            let via = if operation == "page.element.click" {
                element_name.clone()
            } else {
                browser_tool_click_name(data.result.as_ref())
            };
            remember(tab.as_ref(), via.as_deref());
            if succeeded {
                if let Some(tabs) = record(data.result.as_ref())
                    .and_then(|r| r.get("browser"))
                    .and_then(Value::as_object)
                    .and_then(|browser| browser.get("tabs"))
                    .and_then(Value::as_array)
                {
                    for item in tabs {
                        let cloned = record(Some(item)).cloned();
                        remember(cloned.as_ref(), None);
                    }
                }
            }
            let tab_id_from_tab = tab
                .as_ref()
                .and_then(|t| t.get("tabId"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let page_tab = tab_id_from_tab.or_else(|| {
                args.get("tabId").and_then(Value::as_str).filter(|s| !s.is_empty())
            });
            let pkey_opt = page_tab.map(|id| page_key(&json!(id)));
            let page_url = pkey_opt.as_ref().and_then(|key| urls.get(key)).cloned();
            let page = pkey_opt
                .as_ref()
                .and_then(|key| pages.get(key))
                .filter(|label| !label.is_empty())
                .cloned()
                .or_else(|| {
                    let fallback = page_name(record(data.result.as_ref()).and_then(|r| r.get("tab")));
                    (!fallback.is_empty()).then_some(fallback)
                });
            let context = BrowserToolContext {
                session_id: turn.session_id.clone(),
                element: element_name.clone(),
                page,
                url: page_url.clone(),
                address: pkey_opt.as_ref().and_then(|key| addresses.get(key)).cloned(),
                title: page_url.as_deref().and_then(|url| tracker.label(url)).map(str::to_string),
                previous_tab,
                shot: shots
                    .get(&element_key(
                        &maybe_args_snapshot,
                        &json!("visual"),
                    ))
                    .cloned(),
            };
            entries.push((turn_index, tool_index, context));
            if !succeeded {
                continue;
            }
            let result = data.result.as_ref().and_then(Value::as_object);
            let visual = record(result.and_then(|r| r.get("visual")));
            let media_is_image = tool
                .media
                .as_ref()
                .and_then(Value::as_object)
                .and_then(|m| m.get("kind"))
                .and_then(Value::as_str)
                == Some("image");
            let visual_snapshot = visual.and_then(|v| v.get("snapshotId")).and_then(Value::as_str).filter(|s| !s.is_empty());
            let visual_width = visual.and_then(|v| v.get("width")).and_then(num_value);
            let visual_height = visual.and_then(|v| v.get("height")).and_then(num_value);
            if media_is_image {
                if let (Some(snapshot_id), Some(width), Some(height)) = (visual_snapshot, visual_width, visual_height) {
                    shots.insert(
                        element_key(&json!(snapshot_id), &json!("visual")),
                        BrowserToolShot {
                            media: tool.media.clone().unwrap_or(Value::Null),
                            width,
                            height,
                        },
                    );
                }
            }
            let click = record(result.and_then(|r| r.get("click")));
            let snapshot = if operation == "page.elements.snapshot" {
                record(result.and_then(|r| r.get("elements"))).cloned().map(Value::Object)
            } else if operation == "page.visual.click_if_interactive" && click.is_some() {
                let click = click.unwrap();
                let mut elements_array: Vec<Value> = click
                    .get("nearby")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if let Some(target) = click.get("target") {
                    if !target.is_null() {
                        elements_array.push(target.clone());
                    }
                }
                Some(json!({
                    "snapshotId": click.get("elementsSnapshotId").cloned().unwrap_or(Value::Null),
                    "elements": elements_array,
                }))
            } else {
                None
            };
            let Some(snapshot) = snapshot else { continue; };
            let Some(snapshot_obj) = snapshot.as_object() else { continue; };
            let Some(snapshot_id) = snapshot_obj.get("snapshotId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(elements_array) = snapshot_obj.get("elements").and_then(Value::as_array) else {
                continue;
            };
            for item in elements_array {
                let Some(element) = record(Some(item)) else { continue; };
                let name_raw = text(element.get("name"));
                let name = if !name_raw.is_empty() { name_raw } else { text(element.get("text")) };
                let ref_value = element.get("ref").and_then(Value::as_str).filter(|s| !s.is_empty());
                let Some(ref_value) = ref_value else { continue; };
                if name.is_empty() {
                    continue;
                }
                elements.insert(
                    element_key(&json!(snapshot_id), &json!(ref_value)),
                    name,
                );
            }
        }
    }
    BrowserToolContexts { entries }
}

fn point(value: Option<&Value>) -> String {
    let Some(p) = value.and_then(Value::as_object) else { return String::new(); };
    let x = p.get("x").and_then(Value::as_f64);
    let y = p.get("y").and_then(Value::as_f64);
    match (x, y) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
            format!("({}, {})", js_round(x), js_round(y))
        }
        _ => String::new(),
    }
}

fn js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

fn action_table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: std::sync::LazyLock<HashMap<&'static str, &'static str>> = std::sync::LazyLock::new(|| {
        let mut map = HashMap::new();
        for (operation, action) in [
            ("page.wait_for", "waitCondition"),
            ("page.visual.crop", "crop"),
            ("page.text.snapshot", "readText"),
            ("browser.get_history", "listHistory"),
            ("browser.get_downloads", "listDownloads"),
            ("browser.get_device_profiles", "listDevices"),
            ("tab.set_device_mode", "setDevice"),
            ("browser.get_state", "inspectBrowser"),
            ("browser.activate_panel", "showBrowser"),
            ("browser.create_tab", "createTab"),
            ("browser.activate_tab", "activateTab"),
            ("browser.switch_tab", "switchTab"),
            ("browser.release_tab", "releaseTab"),
            ("browser.close_tab", "closeTab"),
            ("tab.get_state", "inspectPage"),
            ("tab.navigate", "navigate"),
            ("tab.search", "search"),
            ("tab.go_back", "back"),
            ("tab.go_forward", "forward"),
            ("tab.reload", "reload"),
            ("tab.stop_loading", "stop"),
            ("tab.wait_for_load", "wait"),
            ("page.visual.snapshot", "screenshot"),
            ("page.visual.click", "click"),
            ("page.visual.click_if_interactive", "guardedClick"),
            ("page.visual.hover", "hover"),
            ("page.visual.scroll", "scroll"),
            ("page.visual.drag", "drag"),
            ("page.visual.type_text", "type"),
            ("page.visual.press_key", "press"),
            ("page.elements.snapshot", "elements"),
            ("page.element.click", "click"),
            ("page.element.hover", "hover"),
            ("page.element.fill", "fill"),
            ("page.element.type_text", "type"),
            ("page.element.press_key", "press"),
            ("page.element.select_option", "select"),
            ("page.element.set_checked", "check"),
            ("page.element.scroll_into_view", "reveal"),
        ] {
            map.insert(operation, action);
        }
        map
    });
    &TABLE
}

pub fn browser_tool_action(args: Option<&Map<String, Value>>) -> (String, String) {
    let operation = args
        .and_then(|a| a.get("operation"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut action = action_table().get(operation.as_str()).copied().unwrap_or("other").to_string();
    if operation == "browser.create_tab"
        && args.and_then(|a| a.get("query")).and_then(Value::as_str).is_some_and(|s| !s.is_empty())
    {
        action = "search".to_string();
    }
    if operation == "page.element.set_checked" && args.and_then(|a| a.get("checked")) == Some(&Value::Bool(false)) {
        action = "uncheck".to_string();
    }
    if operation == "page.visual.click" && args.and_then(|a| a.get("clickCount")).and_then(Value::as_f64) == Some(2.0) {
        action = "doubleClick".to_string();
    } else if operation == "page.visual.click" && args.and_then(|a| a.get("button")).and_then(Value::as_str) == Some("right") {
        action = "rightClick".to_string();
    }
    (operation, action)
}

fn scroll_direction(args: Option<&Map<String, Value>>) -> Option<&'static str> {
    let delta_x = args.and_then(|a| a.get("deltaX")).and_then(Value::as_f64).unwrap_or(0.0);
    let delta_y = args.and_then(|a| a.get("deltaY")).and_then(Value::as_f64).unwrap_or(0.0);
    if delta_x == 0.0 && delta_y == 0.0 {
        return None;
    }
    if delta_y.abs() >= delta_x.abs() {
        Some(if delta_y < 0.0 { "up" } else { "down" })
    } else {
        Some(if delta_x < 0.0 { "left" } else { "right" })
    }
}

fn icon_table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: std::sync::LazyLock<HashMap<&'static str, &'static str>> = std::sync::LazyLock::new(|| {
        let pairs = [
            ("waitCondition", "clock"), ("wait", "clock"), ("crop", "zoom-scan"), ("readText", "file-text"),
            ("listHistory", "history"), ("listDownloads", "download"), ("listDevices", "device-desktop"),
            ("setDevice", "device-desktop"), ("createTab", "tab-new-right"), ("closeTab", "tab-close"),
            ("inspectPage", "eye"), ("navigate", "globe"), ("search", "search"), ("back", "arrow-left"),
            ("forward", "arrow-right"), ("reload", "refresh"), ("stop", "stop"), ("screenshot", "screenshot"),
            ("click", "pointer"), ("doubleClick", "pointer"), ("rightClick", "pointer"), ("guardedClick", "pointer"),
            ("hover", "pointer"), ("drag", "hand"), ("type", "pencil"), ("fill", "pencil"), ("press", "key-command"),
            ("elements", "tree-view"), ("select", "list"), ("check", "checkbox-checked"), ("uncheck", "checkbox-checked"),
            ("reveal", "eye"),
        ];
        pairs.into_iter().collect()
    });
    &TABLE
}

const QUIET_OPERATIONS: &[&str] = &[
    "browser.get_state",
    "browser.activate_panel",
    "browser.activate_tab",
    "browser.release_tab",
    "browser.get_device_profiles",
    "tab.get_state",
    "tab.wait_for_load",
    "page.element.scroll_into_view",
];

pub struct BrowserToolGlyph {
    pub icon: String,
    pub quiet: bool,
}

pub fn browser_tool_glyph(tool: &BrowserToolSource) -> BrowserToolGlyph {
    let data = browser_tool_data(tool);
    let args = data.args.as_ref().and_then(Value::as_object);
    let (operation, action) = browser_tool_action(args);
    let icon = if action == "scroll" {
        format!("arrow-{}", scroll_direction(args).unwrap_or("down"))
    } else {
        icon_table().get(action.as_str()).copied().unwrap_or("browser").to_string()
    };
    let quiet = tool.status.as_deref() == Some("ok")
        && record(data.result.as_ref()).and_then(|r| r.get("ok")) != Some(&Value::Bool(false))
        && QUIET_OPERATIONS.contains(&operation.as_str());
    BrowserToolGlyph { icon, quiet }
}

pub struct BrowserToolPresentationResult {
    pub label: String,
    pub detail: String,
    pub status: String,
}

fn is_num(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn t_params(t: &dyn Translate, key: &str, params: Value) -> String {
    t.t(key, Some(&params))
}

pub fn browser_tool_presentation(
    tool: &BrowserToolSource,
    context: &BrowserToolContext,
    t: &dyn Translate,
    phase: Option<&str>,
) -> BrowserToolPresentationResult {
    let data = browser_tool_data(tool);
    let args = data.args.as_ref().and_then(Value::as_object);
    let result = data.result.as_ref().and_then(Value::as_object);
    let (operation, action) = browser_tool_action(args);
    let status = if tool.status.as_deref() == Some("error")
        || result.and_then(|r| r.get("ok")) == Some(&Value::Bool(false))
    {
        "error".to_string()
    } else {
        tool.status.clone().unwrap_or_default()
    };
    let target = context
        .element
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| t.t("tools.browser.element", None));
    let page = context
        .page
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let fallback = page_name(result.and_then(|r| r.get("tab")));
            (!fallback.is_empty()).then_some(fallback)
        })
        .unwrap_or_default();
    let mut detail = page.clone();
    if operation.starts_with("page.element.") {
        detail = target.clone();
    }
    if action == "search" {
        let query = if phase == Some("approval") {
            args.and_then(|a| a.get("query"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
        } else {
            Some(text(args.and_then(|a| a.get("query"))))
        };
        detail = query.filter(|s| !s.is_empty()).unwrap_or(page.clone());
    } else if action == "navigate" || action == "createTab" {
        detail = match args.and_then(|a| a.get("url")).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(url) => {
                if phase == Some("approval") {
                    url.to_string()
                } else {
                    text(Some(&json!(url_host(url))))
                }
            }
            None => page.clone(),
        };
    } else if action == "type" || action == "fill" {
        let entered = text(args.and_then(|a| a.get("text")));
        detail = if operation.starts_with("page.element.") {
            t_params(
                t,
                "tools.browser.textInElement",
                json!({"text": entered, "target": target}),
            )
        } else {
            t_params(t, "tools.browser.text", json!({"text": entered}))
        };
    } else if action == "press" {
        detail = match args.and_then(|a| a.get("keys")).and_then(Value::as_array) {
            Some(keys) => keys
                .iter()
                .filter_map(|key| key.as_str().map(|s| text(Some(&json!(s)))))
                .collect::<Vec<_>>()
                .join(" + "),
            None => String::new(),
        };
        if let Some(element) = context.element.as_ref().filter(|s| !s.is_empty()) {
            detail = t_params(
                t,
                "tools.browser.keysOnElement",
                json!({"keys": detail, "target": element}),
            );
        }
    } else if action == "select" {
        let option = {
            let label = text(args.and_then(|a| a.get("label")));
            if !label.is_empty() {
                label
            } else {
                let value = text(args.and_then(|a| a.get("value")));
                if !value.is_empty() {
                    value
                } else if let Some(index) = is_num(args.and_then(|a| a.get("index"))) {
                    let index_value = if index.fract() == 0.0 { format!("{}", index as i64) } else { format!("{index}") };
                    t_params(t, "tools.browser.option", json!({"index": index_value}))
                } else {
                    String::new()
                }
            }
        };
        detail = if !option.is_empty() {
            t_params(
                t,
                "tools.browser.optionInElement",
                json!({"option": option, "target": target}),
            )
        } else {
            target.clone()
        };
    } else if operation == "page.visual.click_if_interactive" {
        let click = record(result.and_then(|r| r.get("click")));
        let name = text(click.and_then(|c| c.get("target")).and_then(Value::as_object).and_then(|tg| tg.get("name")));
        detail = if !name.is_empty() { name } else { point(args.and_then(|a| a.get("__self"))) };
        // `point` in the TS reads the args record itself.
        let args_value = data.args.as_ref();
        if detail.is_empty() {
            detail = point(args_value);
        }
        if click.and_then(|c| c.get("outcome")).and_then(Value::as_str) == Some("no_target") {
            if let Some(nearby) = click.and_then(|c| c.get("nearby")).and_then(Value::as_array) {
                let pt = point(args_value);
                detail = format!("{pt} · {}", t_params(t, "tools.browser.nearbyCount", json!({"count": nearby.len()})));
            }
        }
    } else if operation == "page.visual.click" || operation == "page.visual.hover" {
        detail = point(data.args.as_ref());
    } else if action == "drag" {
        detail = [
            point(args.and_then(|a| a.get("from"))),
            point(args.and_then(|a| a.get("to"))),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" → ");
    } else if action == "scroll" {
        detail = match scroll_direction(args) {
            Some(direction) => t.t(&format!("tools.browser.{direction}"), None),
            None => page.clone(),
        };
    } else if action == "elements" {
        let snapshot = record(result.and_then(|r| r.get("elements")));
        if status == "ok" {
            if let Some(elements) = snapshot.and_then(|s| s.get("elements")).and_then(Value::as_array) {
                let count = elements.len();
                let truncated = snapshot.and_then(|s| s.get("truncated")) == Some(&Value::Bool(true));
                let key = if truncated { "tools.browser.elementsAtLeast" } else { "tools.browser.elementsCount" };
                detail = t_params(t, key, json!({"count": count}));
                if !page.is_empty() {
                    detail = format!("{page} · {detail}");
                }
            }
        }
    } else if action == "inspectBrowser" {
        if let Some(tabs) = record(result.and_then(|r| r.get("browser")))
            .and_then(|b| b.get("tabs"))
            .and_then(Value::as_array)
        {
            detail = t_params(t, "tools.browser.tabsCount", json!({"count": tabs.len()}));
        }
    }
    let label = if phase.is_none()
        && status == "ok"
        && operation == "page.visual.click_if_interactive"
        && record(result.and_then(|r| r.get("click"))).and_then(|c| c.get("outcome")).and_then(Value::as_str) == Some("no_target")
    {
        t.t("tools.browser.noClickTarget", None)
    } else if phase.is_none() && status == "cancelled" {
        t.t("tools.browser.cancelled", None)
    } else {
        t.t(
            &format!("tools.browser.actions.{action}.{}", phase.unwrap_or(status.as_str())),
            None,
        )
    };
    BrowserToolPresentationResult { label, detail, status }
}

pub fn browser_approval_presentation(input: &Map<String, Value>, t: &dyn Translate) -> (String, String) {
    let tool = BrowserToolSource {
        arg: Value::Object(input.clone()).to_string(),
        status: Some("running".into()),
        ..Default::default()
    };
    let result = browser_tool_presentation(&tool, &BrowserToolContext::default(), t, Some("approval"));
    (result.label, result.detail)
}

// ---------------------------------------------------------------------------
// Minimal TOON decoder sufficient for browser tool results.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ToonLine {
    indent: usize,
    text: String,
}

fn decode_toon(input: &str) -> Option<Value> {
    let mut lines = Vec::new();
    for raw in input.split('\n') {
        let raw = raw.trim_end_matches('\r');
        if raw.trim().is_empty() {
            continue;
        }
        let indent = raw.chars().take_while(|c| *c == ' ').count();
        if raw[indent..].starts_with('\t') {
            return None;
        }
        lines.push(ToonLine {
            indent,
            text: raw[indent..].to_string(),
        });
    }
    if lines.is_empty() {
        return None;
    }
    let (value, consumed) = parse_toon_block(&lines, 0, lines[0].indent)?;
    (consumed == lines.len()).then_some(value)
}

fn parse_toon_block(lines: &[ToonLine], mut index: usize, indent: usize) -> Option<(Value, usize)> {
    let mut map = Map::new();
    while index < lines.len() {
        let line = &lines[index];
        if line.indent < indent {
            break;
        }
        if line.indent > indent {
            return None;
        }
        let colon = find_unquoted(&line.text, ':')?;
        let header = line.text[..colon].trim();
        let rest = line.text[colon + 1..].trim();
        let (key, bracket) = parse_toon_header(header)?;
        index += 1;
        let value = if let Some((count, fields)) = bracket {
            if !rest.is_empty() {
                let cells = split_toon_row(rest);
                if cells.len() != count {
                    return None;
                }
                Value::Array(cells.into_iter().map(|cell| parse_scalar(cell.trim())).collect())
            } else if let Some(fields) = fields {
                if index >= lines.len() || lines[index].indent <= indent {
                    return None;
                }
                let row_indent = lines[index].indent;
                let mut rows = Vec::with_capacity(count);
                for _ in 0..count {
                    if index >= lines.len() || lines[index].indent != row_indent {
                        return None;
                    }
                    let cells = split_toon_row(&lines[index].text);
                    if cells.len() != fields.len() {
                        return None;
                    }
                    let mut row = Map::new();
                    for (field, cell) in fields.iter().zip(cells.iter()) {
                        row.insert(field.clone(), parse_scalar(cell.trim()));
                    }
                    rows.push(Value::Object(row));
                    index += 1;
                }
                if index < lines.len() && lines[index].indent > indent {
                    return None;
                }
                Value::Array(rows)
            } else {
                if index >= lines.len() || lines[index].indent <= indent {
                    return None;
                }
                let item_indent = lines[index].indent;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    if index >= lines.len() || lines[index].indent != item_indent {
                        return None;
                    }
                    let item_text = lines[index].text.strip_prefix("- ")?;
                    items.push(parse_scalar(item_text.trim()));
                    index += 1;
                }
                if index < lines.len() && lines[index].indent > indent {
                    return None;
                }
                Value::Array(items)
            }
        } else if rest.is_empty() {
            if index < lines.len() && lines[index].indent > indent {
                let child_indent = lines[index].indent;
                let (child, next) = parse_toon_block(lines, index, child_indent)?;
                index = next;
                child
            } else {
                return None;
            }
        } else {
            parse_scalar(rest)
        };
        map.insert(key, value);
    }
    Some((Value::Object(map), index))
}

fn find_unquoted(value: &str, needle: char) -> Option<usize> {
    let bytes = value.as_bytes();
    let needle_byte = needle as u8;
    let mut quoted = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i];
        if quoted {
            if ch == b'\\' {
                i += 2;
                continue;
            }
            if ch == b'"' {
                quoted = false;
            }
        } else if ch == b'"' {
            quoted = true;
        } else if ch == needle_byte {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_toon_header(header: &str) -> Option<(String, Option<(usize, Option<Vec<String>>)>)> {
    let Some(open) = header.find('[') else {
        let key = header.trim();
        if key.is_empty() {
            return None;
        }
        return Some((unquote_key(key), None));
    };
    let key = header[..open].trim();
    if key.is_empty() {
        return None;
    }
    let close = header[open + 1..].find(']')? + open + 1;
    let count: usize = header[open + 1..close].trim().parse().ok()?;
    let tail = header[close + 1..].trim();
    let fields = if tail.starts_with('{') && tail.ends_with('}') {
        Some(
            split_toon_row(&tail[1..tail.len() - 1])
                .into_iter()
                .map(|field| unquote_key(field.trim()))
                .collect(),
        )
    } else if tail.is_empty() {
        None
    } else {
        return None;
    };
    Some((unquote_key(key), Some((count, fields))))
}

fn unquote_key(key: &str) -> String {
    if key.starts_with('"') && key.ends_with('"') {
        serde_json::from_str::<String>(key).unwrap_or_else(|_| key.trim_matches('"').to_string())
    } else {
        key.to_string()
    }
}

fn split_toon_row(row: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = row.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            current.push(ch);
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else if ch == '"' {
                quoted = false;
            }
        } else if ch == '"' {
            quoted = true;
            current.push(ch);
        } else if ch == ',' {
            out.push(current);
            current = String::new();
        } else {
            current.push(ch);
        }
    }
    out.push(current);
    out.into_iter().map(|cell| cell.trim().to_string()).collect()
}

fn parse_scalar(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        if let Ok(text) = serde_json::from_str::<String>(trimmed) {
            return Value::String(text);
        }
    }
    match trimmed {
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        "null" => return Value::Null,
        _ => {}
    }
    if let Ok(int) = trimmed.parse::<i64>() {
        return json!(int);
    }
    if let Ok(float) = trimmed.parse::<f64>() {
        if float.is_finite() {
            return json!(float);
        }
    }
    Value::String(trimmed.to_string())
}

fn current(
    entry_arg: Option<&str>,
    entry_result_text: Option<&str>,
    entry_output: Option<&[String]>,
    tool_arg: Option<&str>,
    tool_result_text: Option<&str>,
    tool_output: Option<&[String]>,
) -> bool {
    if entry_arg != tool_arg || entry_result_text != tool_result_text {
        return false;
    }
    match (entry_output, tool_output) {
        (None, None) => true,
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(operation: &str, extra: Value, result: Option<Value>, status: &str) -> BrowserToolSource {
        let mut args = Map::new();
        args.insert("protocol".into(), json!(BROWSER_PROTOCOL));
        args.insert("operation".into(), json!(operation));
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                args.insert(k, v);
            }
        }
        let result_value = result.map(|value| {
            let mut map = match value {
                Value::Object(map) => map,
                other => {
                    let mut inner = Map::new();
                    inner.insert("value".into(), other);
                    inner
                }
            };
            map.entry("operation").or_insert(json!(operation));
            map.entry("ok").or_insert(json!(true));
            Value::Object(map)
        });
        BrowserToolSource {
            id: Some("t".into()),
            name: Some(BROWSER_TOOL_NAME.into()),
            arg: Value::Object(args).to_string(),
            output: result_value.map(|r| vec![r.to_string()]),
            result_text: None,
            status: Some(status.into()),
            agent_id: None,
            media: None,
        }
    }

    #[test]
    fn parses_json_and_toon_tool_results() {
        let data = browser_tool_data(&tool("tab.navigate", json!({"tabId": "t1", "url": "https://a.test/"}), Some(json!({"tab": {"tabId": "t1"}})), "ok"));
        assert!(data.args.is_some());
        assert_eq!(data.result.unwrap()["tab"]["tabId"], "t1");

        let toon = "ok: true\noperation: page.visual.snapshot\ntab:\n  tabId: panel-tab-16\n  title: Nagasaki travel guide\n  url: \"https://www.example.com/nagasaki\"\nvisual:\n  snapshotId: visual-16\n  mimeType: image/png\n  width: 800\n  height: 600";
        let decoded = decode_toon(toon).unwrap();
        assert_eq!(decoded["tab"]["title"], "Nagasaki travel guide");
        assert_eq!(decoded["visual"]["width"], 800);
        assert_eq!(decoded["tab"]["url"], "https://www.example.com/nagasaki");
        let toon_tool = BrowserToolSource {
            name: Some(BROWSER_TOOL_NAME.into()),
            arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "page.visual.snapshot"}).to_string(),
            output: Some(vec![toon.into()]),
            status: Some("ok".into()),
            ..Default::default()
        };
        assert_eq!(browser_tool_data(&toon_tool).result.unwrap()["ok"], true);
        assert!(decode_toon("ok: true\nitems[3]: a,b").is_none());
        assert!(leading_json_record("x {\"ok\":true}").is_none());
        assert_eq!(leading_json_record("  {\"ok\":true} trailing").unwrap()["ok"], true);
    }

    #[test]
    fn action_glyph_and_presentation() {
        let run = tool("page.visual.click", json!({"x": 10, "y": 20, "clickCount": 2}), Some(json!({"tab": {"tabId": "t1", "title": "T", "url": "https://a.test/x"}})), "ok");
        let args = Map::new();
        let _ = args;
        let (_, action) = browser_tool_action(Some(json!({"operation": "page.visual.click", "clickCount": 2}).as_object().unwrap()));
        assert_eq!(action, "doubleClick");
        let glyph = browser_tool_glyph(&run);
        assert_eq!(glyph.icon, "pointer");
        assert!(!glyph.quiet);
        let quiet = tool("tab.get_state", json!({"tabId": "t1"}), Some(json!({"tab": {"tabId": "t1", "title": "T", "url": "https://a.test/x"}})), "ok");
        assert!(browser_tool_glyph(&quiet).quiet);
        let t = SimpleTranslator { prefix: "tr:".to_string() };
        let ctx = BrowserToolContext { element: None, page: Some("Page".into()), ..Default::default() };
        let click_point = tool("page.visual.click", json!({"x": 1.5, "y": 2.4}), Some(json!({"click": {"outcome": "clicked", "target": {"name": "Btn"}}})), "ok");
        let out = browser_tool_presentation(&click_point, &ctx, &t, None);
        assert_eq!(out.label, "tr:tools.browser.actions.click.ok");
        assert_eq!(out.detail, "(2, 2)");
        let no_target = tool("page.visual.click_if_interactive", json!({"x": 1, "y": 2}), Some(json!({"click": {"outcome": "no_target", "nearby": [1, 2]}})), "ok");
        let out = browser_tool_presentation(&no_target, &ctx, &t, None);
        assert_eq!(out.detail, "(1, 2) · tr:tools.browser.nearbyCount{\"count\":2}");
        assert_eq!(out.label, "tr:tools.browser.noClickTarget");
        let cancelled = tool("tab.navigate", json!({"url": "https://a.test/x"}), None, "cancelled");
        let out = browser_tool_presentation(&cancelled, &ctx, &t, None);
        assert_eq!(out.label, "tr:tools.browser.cancelled");
    }

    #[test]
    fn contexts_track_pages_elements_and_shots() {
        let observed = tool(
            "page.elements.snapshot",
            json!({"tabId": "t1"}),
            Some(json!({"tab": {"tabId": "t1", "url": "https://a.test/", "title": "A"}, "elements": {"snapshotId": "s1", "elements": [{"ref": "e1", "name": "新闻"}]}})),
            "ok",
        );
        let clicked = tool(
            "page.element.click",
            json!({"tabId": "t1", "snapshotId": "s1", "ref": "e1"}),
            Some(json!({"tab": {"tabId": "t1", "url": "https://a.test/next", "title": "A"}})),
            "ok",
        );
        let contexts = browser_tool_contexts(&[BrowserTurnSource {
            session_id: Some("s".into()),
            tools: vec![observed, clicked],
        }]);
        let clicked_ctx = contexts.get(0, 1).unwrap();
        assert_eq!(clicked_ctx.element.as_deref(), Some("新闻"));
        assert_eq!(clicked_ctx.page.as_deref(), Some("新闻"));
        assert_eq!(clicked_ctx.url.as_deref(), Some("https://a.test/next"));
        assert_eq!(clicked_ctx.title.as_deref(), Some("新闻"));
        let receipt = BrowserToolSource {
            name: Some(BROWSER_TOOL_NAME.into()),
            arg: json!({"protocol": BROWSER_PROTOCOL, "operation": "tab.navigate"}).to_string(),
            output: Some(vec![json!({"ok": true, "receipt": "r-0123456789ab"}).to_string()]),
            status: Some("ok".into()),
            ..Default::default()
        };
        assert_eq!(browser_tool_receipt(&receipt).as_deref(), Some("r-0123456789ab"));
        let bad_receipt = BrowserToolSource {
            output: Some(vec![json!({"ok": true, "receipt": "r-XYZ"}).to_string()]),
            ..receipt.clone()
        };
        assert_eq!(browser_tool_receipt(&bad_receipt), None);
    }
}