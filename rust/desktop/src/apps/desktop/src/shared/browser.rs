//! Browser address normalization (shared/browser.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::pathEncoding::*;
use crate::apps::desktop::src::shared::browser_schema::is_browser_schema_id;
use crate::apps::desktop::src::shared::browser_zoom::is_browser_zoom_factor;

pub const BROWSER_STATE_URL_MAX: usize = 4_096;
pub const BROWSER_STATE_TITLE_MAX: usize = 512;
pub const BROWSER_STATE_FAVICON_MAX: usize = 128 * 1_024;

/// shared/browser.ts: asBrowserFavicon
pub fn as_browser_favicon(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let units = text.encode_utf16().count();
    if units < 1 || units > BROWSER_STATE_FAVICON_MAX {
        return None;
    }
    if text.starts_with("data:image/") {
        return Some(text.to_string());
    }
    let url = reqwest::Url::parse(text).ok()?;
    match url.scheme() {
        "http" | "https" => Some(text.to_string()),
        _ => None,
    }
}

pub fn normalize_browser_address(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("地址为空".to_string());
    }
    if trimmed.len() > 4096 {
        return Err("地址过长".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("地址包含控制字符".to_string());
    }
    let has_ws = trimmed.chars().any(|c| c.is_whitespace());
    let lower = trimmed.to_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://")) && !has_ws {
        let after_scheme = lower.find("://").map(|i| i + 3).unwrap_or(0);
        let host = trimmed[after_scheme..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        if host.is_empty() {
            return Err("地址缺少主机名".to_string());
        }
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("//") && !has_ws {
        return Ok(format!("https:{trimmed}"));
    }
    if !has_ws {
        let head = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        let head_lower = head.to_lowercase();
        let (host_part, port_part) = match head_lower.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
            _ => (head_lower.as_str(), None),
        };
        let is_localhost = host_part == "localhost"
            || host_part == "[::1]"
            || {
                let octets: Vec<&str> = host_part.split('.').collect();
                octets.len() == 4
                    && octets.first() == Some(&"127")
                    && octets
                        .iter()
                        .all(|o| !o.is_empty() && o.len() <= 3 && o.chars().all(|c| c.is_ascii_digit()))
            };
        let is_host_port = port_part.is_some()
            && !head_lower.is_empty()
            && head_lower
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'));
        if is_localhost || is_host_port {
            return Ok(format!("http://{trimmed}"));
        }
    }
    if trimmed.contains("://") && !has_ws {
        return Err("不支持的协议".to_string());
    }
    if !has_ws {
        let head = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        let (host_part, port_ok) = match head.split_once(':') {
            Some((h, p)) => (h, !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())),
            None => (head, true),
        };
        let is_domain = port_ok
            && host_part
                .split_once('.')
                .map(|(a, b)| !a.is_empty() && !b.is_empty())
                .unwrap_or(false);
        if is_domain {
            return Ok(format!("https://{trimmed}"));
        }
    }
    let engine = read_local_json("browser-prefs.json")
        .get("searchEngine")
        .and_then(Value::as_str)
        .unwrap_or("google")
        .to_string();
    let (base, param) = match engine.as_str() {
        "bing" => ("https://www.bing.com/search", "q"),
        "duckduckgo" => ("https://duckduckgo.com/", "q"),
        "baidu" => ("https://www.baidu.com/s", "wd"),
        _ => ("https://www.google.com/search", "q"),
    };
    Ok(format!(
        "{base}?{param}={}",
        url_escape_segment(trimmed)
    ))
}

/// `createBrowserId`: `browser-<uuid v4>`.
pub fn create_browser_id() -> String {
    format!("browser-{}", uuid_v4_string())
}

/// `EMPTY_BROWSER_STATE`.
pub fn empty_browser_state_value() -> Value {
    json!({
        "url": "",
        "title": "",
        "loading": false,
        "canGoBack": false,
        "canGoForward": false,
    })
}

fn browser_state_opt_bool(record: &serde_json::Map<String, Value>, key: &str) -> bool {
    match record.get(key) {
        None => true,
        Some(flag) => flag.is_boolean(),
    }
}

/// `isBrowserState`: `BrowserStateSchema` plus the favicon URL rule.
pub fn is_browser_state(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let Some(url) = record.get("url").and_then(Value::as_str) else {
        return false;
    };
    if url.encode_utf16().count() > BROWSER_STATE_URL_MAX {
        return false;
    }
    let Some(title) = record.get("title").and_then(Value::as_str) else {
        return false;
    };
    if title.encode_utf16().count() > BROWSER_STATE_TITLE_MAX {
        return false;
    }
    for key in ["loading", "canGoBack", "canGoForward"] {
        if record.get(key).and_then(Value::as_bool).is_none() {
            return false;
        }
    }
    if let Some(favicon) = record.get("favicon") {
        if as_browser_favicon(favicon).is_none() {
            return false;
        }
    }
    if let Some(zoom) = record.get("zoomFactor") {
        if !is_browser_zoom_factor(zoom) {
            return false;
        }
    }
    for key in ["urlTruncated", "emulateFocus", "muted", "renderable"] {
        if !browser_state_opt_bool(record, key) {
            return false;
        }
    }
    if let Some(device) = record.get("device") {
        if !is_browser_device_state(device) {
            return false;
        }
    }
    if let Some(error) = record.get("error") {
        if !error.is_string() {
            return false;
        }
    }
    true
}

/// `asBrowserId`: a browser schema id, else null.
pub fn as_browser_id(value: &Value) -> Option<String> {
    is_browser_schema_id(value).then(|| value.as_str().unwrap_or_default().to_string())
}

/// `isBrowserStateEvent`.
pub fn is_browser_state_event(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    record.get("browserId").map(is_browser_schema_id).unwrap_or(false)
        && record.get("state").map(is_browser_state).unwrap_or(false)
}

/// `isBrowserTabCommand`: closed object with a browser id and a known action.
pub fn is_browser_tab_command(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if record.len() != 2 {
        return false;
    }
    if !record.get("browserId").map(is_browser_schema_id).unwrap_or(false) {
        return false;
    }
    record
        .get("action")
        .and_then(Value::as_str)
        .map(|action| matches!(action, "copy-url" | "open-external" | "mute" | "unmute"))
        .unwrap_or(false)
}

/// `asBrowserFocusEmulationRequest`: `{ browserId, enabled }`.
pub fn as_browser_focus_emulation_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let enabled = record.get("enabled")?.as_bool()?;
    Some(json!({ "browserId": browser_id, "enabled": enabled }))
}

/// `asBrowserNavigateRequest`: non-blank address plus the optional suffix.
pub fn as_browser_navigate_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let address = record.get("address")?.as_str()?;
    let units = address.encode_utf16().count();
    if units < 1 || units > BROWSER_STATE_URL_MAX || address.trim().is_empty() {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("browserId".into(), browser_id.clone());
    out.insert("address".into(), json!(address));
    if let Some(suffix) = record.get("urlSuffix") {
        let suffix = suffix.as_str()?;
        if suffix.encode_utf16().count() > BROWSER_STATE_URL_MAX {
            return None;
        }
        out.insert("urlSuffix".into(), json!(suffix));
    }
    Some(Value::Object(out))
}

/// `asBrowserCloneRequest`: two distinct browser ids.
pub fn as_browser_clone_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let source_id = record.get("sourceId")?;
    let target_id = record.get("targetId")?;
    if !is_browser_schema_id(source_id) || !is_browser_schema_id(target_id) {
        return None;
    }
    if source_id == target_id {
        return None;
    }
    Some(json!({ "sourceId": source_id, "targetId": target_id }))
}

/// `asBrowserZoomRequest`: `{ browserId, action }`.
pub fn as_browser_zoom_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !matches!(action, "in" | "out" | "reset") {
        return None;
    }
    Some(json!({ "browserId": browser_id, "action": action }))
}

/// `asBrowserBoundsRequest`: rounded bounds.
pub fn as_browser_bounds_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let bounds = as_browser_bounds(record.get("bounds")?)?;
    Some(json!({ "browserId": browser_id, "bounds": browser_bounds_to_json(&bounds) }))
}

/// `asBrowserVisibilityRequest`: `{ browserId, visible }`.
pub fn as_browser_visibility_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let visible = record.get("visible")?.as_bool()?;
    Some(json!({ "browserId": browser_id, "visible": visible }))
}

/// `asBrowserOcclusionRequest`: `{ browserId, occluded }`.
pub fn as_browser_occlusion_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let occluded = record.get("occluded")?.as_bool()?;
    Some(json!({ "browserId": browser_id, "occluded": occluded }))
}

/// `asBrowserFindRequest` (`pageValidators.find`).
pub fn as_browser_find_request(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let text = record.get("text")?.as_str()?;
    if text.encode_utf16().count() > 4096 {
        return None;
    }
    let forward = record.get("forward")?.as_bool()?;
    let find_next = record.get("findNext")?.as_bool()?;
    Some(json!({
        "browserId": browser_id,
        "text": text,
        "forward": forward,
        "findNext": find_next,
    }))
}

/// `pageValidators.openLink`: `{ browserId, url, background? }`.
pub fn as_browser_open_link(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let browser_id = record.get("browserId")?;
    if !is_browser_schema_id(browser_id) {
        return None;
    }
    let url = record.get("url")?.as_str()?;
    if url.encode_utf16().count() > 32768 {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("browserId".into(), browser_id.clone());
    out.insert("url".into(), json!(url));
    if let Some(background) = record.get("background") {
        let background = background.as_bool()?;
        out.insert("background".into(), json!(background));
    }
    Some(Value::Object(out))
}
