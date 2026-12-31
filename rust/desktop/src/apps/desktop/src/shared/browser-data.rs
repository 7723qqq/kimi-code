//! Browser capture/reference data projection (shared/browser-data.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use serde_json::Map;
use crate::apps::desktop::src::shared::browser_zoom::is_browser_zoom_factor;

#[derive(Clone, Debug, Default)]
pub struct BrowserCaptureScreenshotData {
    pub attachment_id: String,
    pub crop: (f64, f64, f64, f64),
    pub pixel_width: i64,
    pub pixel_height: i64,
}

#[derive(Clone, Debug)]
pub struct BrowserCaptureData {
    pub id: String,
    pub binding_id: Option<String>,
    pub ordinal: i64,
    pub label: String,
    pub captured_at: String,
    pub captured_ms: i64,
    pub page_url: String,
    pub page_title: String,
    pub is_region: bool,
    pub tag_name: String,
    pub attributes: Vec<(String, String)>,
    pub attributes_truncated: bool,
    pub role: Option<String>,
    pub accessible_name: Option<String>,
    pub text: Option<String>,
    pub selector: Option<String>,
    pub xpath: Option<String>,
    pub frame_path: Vec<String>,
    pub bounds: (f64, f64, f64, f64),
    pub viewport: (f64, f64, f64, f64, f64, f64),
    pub screenshot: Option<BrowserCaptureScreenshotData>,
    pub tab_id: String,
}

impl BrowserCaptureData {
    pub fn binding_id(&self) -> &str {
        self.binding_id.as_deref().unwrap_or(&self.id)
    }
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    pub fn to_wire_json(&self) -> Value {
        let mut target = json!({
            "kind": if self.is_region { "region" } else { "element" },
            "bounds": { "x": self.bounds.0, "y": self.bounds.1, "width": self.bounds.2, "height": self.bounds.3 },
        });
        if !self.is_region {
            let obj = target.as_object_mut().unwrap();
            obj.insert("tagName".to_string(), json!(self.tag_name));
            if !self.attributes.is_empty() {
                obj.insert(
                    "attributes".to_string(),
                    Value::Object(
                        self.attributes
                            .iter()
                            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                            .collect::<serde_json::Map<String, Value>>(),
                    ),
                );
            }
            if self.attributes_truncated {
                obj.insert("attributesTruncated".to_string(), json!(true));
            }
            if let Some(v) = &self.role {
                obj.insert("role".to_string(), json!(v));
            }
            if let Some(v) = &self.accessible_name {
                obj.insert("accessibleName".to_string(), json!(v));
            }
            if let Some(v) = &self.text {
                obj.insert("text".to_string(), json!(v));
            }
            let mut locator = serde_json::Map::new();
            if let Some(v) = &self.selector {
                locator.insert("selector".to_string(), json!(v));
            }
            if let Some(v) = &self.xpath {
                locator.insert("xpath".to_string(), json!(v));
            }
            if !self.frame_path.is_empty() {
                locator.insert("framePath".to_string(), json!(self.frame_path));
            }
            if !locator.is_empty() {
                obj.insert("locator".to_string(), Value::Object(locator));
            }
        }
        let mut capture = json!({
            "version": 1,
            "id": self.id,
            "ordinal": self.ordinal,
            "label": self.label,
            "capturedAt": self.captured_at,
            "page": { "url": self.page_url, "title": self.page_title },
            "target": target,
            "viewport": {
                "width": self.viewport.0, "height": self.viewport.1,
                "scrollX": self.viewport.2, "scrollY": self.viewport.3,
                "zoomFactor": self.viewport.4, "devicePixelRatio": self.viewport.5,
            },
        });
        let obj = capture.as_object_mut().unwrap();
        if let Some(b) = &self.binding_id {
            obj.insert("bindingId".to_string(), json!(b));
        }
        if let Some(s) = &self.screenshot {
            obj.insert(
                "screenshot".to_string(),
                json!({
                    "attachmentId": s.attachment_id,
                    "crop": { "x": s.crop.0, "y": s.crop.1, "width": s.crop.2, "height": s.crop.3 },
                    "pixelWidth": s.pixel_width,
                    "pixelHeight": s.pixel_height,
                }),
            );
        }
        capture
    }
}

#[derive(Clone, Debug)]
pub struct BrowserReferenceData {
    pub id: String,
    pub capture_id: String,
    pub comment: Option<String>,
    pub include_screenshot: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct BrowserAnnotationPending {
    pub capture_id: String,
    pub existing_ref: Option<String>,
    pub read_only: bool,
}

pub fn browser_ref_id_valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn browser_capture_days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn browser_capture_civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn browser_format_iso_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let rem = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, mo, d) = browser_capture_civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{rem:03}Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

pub fn browser_capture_epoch_ms(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() != 24
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
    {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> {
        let mut n: i64 = 0;
        for &c in &b[from..to] {
            if !c.is_ascii_digit() {
                return None;
            }
            n = n * 10 + (c - b'0') as i64;
        }
        Some(n)
    };
    let (y, mo, d, h, mi, s, msec) = (
        num(0, 4)?,
        num(5, 7)?,
        num(8, 10)?,
        num(11, 13)?,
        num(14, 16)?,
        num(17, 19)?,
        num(20, 23)?,
    );
    if !(1..=12).contains(&mo) || d < 1 || d > 31 || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let days = browser_capture_days_from_civil(y, mo, d);
    let ms = (((days * 86400 + h * 3600 + mi * 60 + s) * 1000) + msec) as i64;
    if browser_format_iso_ms(ms) != value {
        return None;
    }
    Some(ms)
}

pub fn browser_format_abs_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (y, mo, d) = browser_capture_civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

pub fn browser_capture_rect(value: &Value) -> Option<(f64, f64, f64, f64)> {
    let num = |k: &str, min: f64, max: f64| -> Option<f64> {
        let v = value.get(k)?.as_f64()?;
        if v.is_finite() && v >= min && v <= max {
            Some(v)
        } else {
            None
        }
    };
    Some((
        num("x", -1_000_000.0, 1_000_000.0)?,
        num("y", -1_000_000.0, 1_000_000.0)?,
        num("width", 0.01, 1_000_000.0)?,
        num("height", 0.01, 1_000_000.0)?,
    ))
}

pub fn parse_browser_capture(value: &Value, tab_id: &str) -> Option<BrowserCaptureData> {
    let binding_id = match value.get("bindingId") {
        None => None,
        Some(v) => {
            let s = v.as_str()?;
            if !browser_ref_id_valid(s) {
                return None;
            }
            Some(s.to_string())
        }
    };
    if value.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }
    let id = value.get("id").and_then(Value::as_str)?;
    if !browser_ref_id_valid(id) {
        return None;
    }
    let ordinal = value.get("ordinal").and_then(Value::as_i64)?;
    if ordinal < 1 || ordinal > 1_000_000 {
        return None;
    }
    let label = value.get("label").and_then(Value::as_str)?;
    if label.is_empty() || label.chars().count() > 256 {
        return None;
    }
    let captured_at = value.get("capturedAt").and_then(Value::as_str)?;
    let captured_ms = browser_capture_epoch_ms(captured_at)?;
    let page = value.get("page")?;
    let page_url = page.get("url").and_then(Value::as_str)?;
    let page_title = page.get("title").and_then(Value::as_str)?;
    if page_url.chars().count() > 32_768 || page_title.chars().count() > 1_024 {
        return None;
    }
    let lower_url = page_url.to_ascii_lowercase();
    if !(lower_url.starts_with("http://")
        || lower_url.starts_with("https://")
        || lower_url.starts_with("file:"))
    {
        return None;
    }
    let target = value.get("target")?;
    let bounds = browser_capture_rect(target.get("bounds")?)?;
    let kind = target.get("kind").and_then(Value::as_str)?;
    let mut out = BrowserCaptureData {
        id: id.to_string(),
        binding_id,
        ordinal,
        label: label.to_string(),
        captured_at: captured_at.to_string(),
        captured_ms,
        page_url: page_url.to_string(),
        page_title: page_title.to_string(),
        is_region: false,
        tag_name: String::new(),
        attributes: Vec::new(),
        attributes_truncated: false,
        role: None,
        accessible_name: None,
        text: None,
        selector: None,
        xpath: None,
        frame_path: Vec::new(),
        bounds,
        viewport: (0.0, 0.0, 0.0, 0.0, 1.0, 1.0),
        screenshot: None,
        tab_id: tab_id.to_string(),
    };
    if kind == "region" {
        out.is_region = true;
    } else if kind == "element" {
        let tag = target.get("tagName").and_then(Value::as_str)?;
        if tag.is_empty() || tag.chars().count() > 128 {
            return None;
        }
        out.tag_name = tag.to_string();
        let opt_text = |k: &str, max: usize| -> Option<Option<String>> {
            match target.get(k) {
                None => Some(None),
                Some(v) => {
                    let s = v.as_str()?;
                    if s.chars().count() > max {
                        return None;
                    }
                    Some(Some(s.to_string()))
                }
            }
        };
        out.role = opt_text("role", 128)?;
        out.accessible_name = opt_text("accessibleName", 2000)?;
        out.text = opt_text("text", 4000)?;
        if let Some(attrs) = target.get("attributes") {
            let obj = attrs.as_object()?;
            if obj.len() > 128 {
                return None;
            }
            let re_ok = |k: &str| -> bool {
                const FIXED: [&str; 11] = [
                    "id", "class", "href", "target", "src", "alt", "type", "name", "placeholder",
                    "disabled", "readonly",
                ];
                FIXED.contains(&k)
                    || (k.starts_with("data-")
                        && k.len() > 5
                        && k[5..]
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "_-. :".contains(c) || c == ':'))
            };
            let mut total = 0usize;
            for (k, v) in obj {
                let val = v.as_str()?;
                if !re_ok(k) || k.len() > 128 || val.chars().count() > 4096 {
                    return None;
                }
                total += k.len() + val.len();
                if total > 32768 {
                    return None;
                }
                out.attributes.push((k.clone(), val.to_string()));
            }
        }
        if let Some(v) = target.get("attributesTruncated") {
            out.attributes_truncated = v.as_bool()?;
        }
        if let Some(loc) = target.get("locator") {
            out.selector = opt_in(loc.get("selector"), 4096)?;
            out.xpath = opt_in(loc.get("xpath"), 4096)?;
            if let Some(fp) = loc.get("framePath") {
                let arr = fp.as_array()?;
                if arr.len() > 16 {
                    return None;
                }
                for item in arr {
                    let s = item.as_str()?;
                    if s.chars().count() > 4096 {
                        return None;
                    }
                    out.frame_path.push(s.to_string());
                }
            }
        }
    } else {
        return None;
    }
    fn opt_in(v: Option<&Value>, max: usize) -> Option<Option<String>> {
        match v {
            None => Some(None),
            Some(v) => {
                let s = v.as_str()?;
                if s.chars().count() > max {
                    return None;
                }
                Some(Some(s.to_string()))
            }
        }
    }
    let vp = value.get("viewport")?;
    let vp_num = |k: &str, min: f64, max: f64| -> Option<f64> {
        let v = vp.get(k)?.as_f64()?;
        if v.is_finite() && v >= min && v <= max {
            Some(v)
        } else {
            None
        }
    };
    out.viewport = (
        vp_num("width", 1.0, 1_000_000.0)?,
        vp_num("height", 1.0, 1_000_000.0)?,
        vp_num("scrollX", -1_000_000.0, 1_000_000.0)?,
        vp_num("scrollY", -1_000_000.0, 1_000_000.0)?,
        vp_num("zoomFactor", 0.01, 64.0)?,
        vp_num("devicePixelRatio", 0.01, 64.0)?,
    );
    if let Some(raw) = value.get("screenshot") {
        let attachment_id = raw
            .get("attachmentId")
            .and_then(Value::as_str)?
            .to_string();
        if !browser_ref_id_valid(&attachment_id) {
            return None;
        }
        let pw = raw.get("pixelWidth").and_then(Value::as_i64)?;
        let ph = raw.get("pixelHeight").and_then(Value::as_i64)?;
        if !(1..=32768).contains(&pw) || !(1..=32768).contains(&ph) {
            return None;
        }
        let crop = browser_capture_rect(raw.get("crop")?)?;
        if crop.0 < 0.0
            || crop.1 < 0.0
            || crop.0 + crop.2 > out.viewport.0 + 1.0
            || crop.1 + crop.3 > out.viewport.1 + 1.0
        {
            return None;
        }
        out.screenshot = Some(BrowserCaptureScreenshotData {
            attachment_id,
            crop,
            pixel_width: pw,
            pixel_height: ph,
        });
    }
    Some(out)
}

pub fn browser_capture_truncate_graphemes(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        text.to_string()
    } else {
        chars[..max].iter().collect()
    }
}

pub fn browser_target_name(capture: &BrowserCaptureData) -> (String, Option<String>) {
    if capture.is_region {
        return ("region".to_string(), None);
    }
    let tag = capture.tag_name.to_lowercase();
    let role = capture.role.as_deref().map(|r| r.to_lowercase());
    let kind = if role.as_deref() == Some("button") || tag == "button" {
        "button"
    } else if role.as_deref() == Some("img") || tag == "img" {
        "image"
    } else if role.as_deref() == Some("link") || tag == "a" {
        "link"
    } else if role.as_deref() == Some("heading")
        || (tag.len() == 2 && tag.starts_with('h') && tag[1..].chars().all(|c| ('1'..='6').contains(&c)))
    {
        "heading"
    } else if matches!(
        role.as_deref(),
        Some("textbox" | "searchbox" | "combobox" | "checkbox" | "radio" | "switch" | "slider")
    ) || ["input", "textarea", "select"].contains(&tag.as_str())
    {
        "input"
    } else {
        "element"
    };
    let collapsed = |s: &str| -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    if let Some(name) = &capture.accessible_name {
        let name = collapsed(name);
        if !name.is_empty() {
            return (
                kind.to_string(),
                Some(browser_capture_truncate_graphemes(&name, 32)),
            );
        }
    }
    if let Some(text) = &capture.text {
        let visible = text.trim();
        let gqlen = visible.chars().count();
        if !visible.is_empty()
            && (kind != "element" || ["span", "p", "label"].contains(&tag.as_str()))
            && !visible.contains('\n')
            && !visible.contains('\r')
            && gqlen <= 64
        {
            return (
                kind.to_string(),
                Some(browser_capture_truncate_graphemes(&collapsed(visible), 32)),
            );
        }
    }
    (kind.to_string(), None)
}

// ---------------------------------------------------------------------------
// `shared/browser-data.ts` validators.
// ---------------------------------------------------------------------------

fn data_str_max(value: &Value, max: usize) -> bool {
    value
        .as_str()
        .map(|text| text.encode_utf16().count() <= max)
        .unwrap_or(false)
}

fn data_number(value: &Value) -> bool {
    value.as_f64().map(|number| number.is_finite()).unwrap_or(false)
}

fn is_browser_history_entry_schema(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !obj.get("id").map(|v| data_str_max(v, 128)).unwrap_or(false) {
        return false;
    }
    if !obj
        .get("url")
        .map(|v| data_str_max(v, BROWSER_RECORD_URL_MAX))
        .unwrap_or(false)
    {
        return false;
    }
    if !obj
        .get("title")
        .map(|v| data_str_max(v, BROWSER_RECORD_TITLE_MAX))
        .unwrap_or(false)
    {
        return false;
    }
    if let Some(favicon) = obj.get("favicon") {
        if !favicon.is_string() {
            return false;
        }
    }
    obj.get("visitedAt").map(data_number).unwrap_or(false)
}

fn is_browser_download_entry_schema(obj: &Map<String, Value>) -> bool {
    if !obj.get("id").map(|v| data_str_max(v, 128)).unwrap_or(false) {
        return false;
    }
    if !obj
        .get("url")
        .map(|v| data_str_max(v, BROWSER_RECORD_URL_MAX))
        .unwrap_or(false)
    {
        return false;
    }
    for key in ["urlTruncated", "pathTruncated"] {
        if let Some(flag) = obj.get(key) {
            if !flag.is_boolean() {
                return false;
            }
        }
    }
    if !obj
        .get("filename")
        .map(|v| data_str_max(v, BROWSER_RECORD_FILENAME_MAX))
        .unwrap_or(false)
    {
        return false;
    }
    if let Some(save_path) = obj.get("savePath") {
        if !data_str_max(save_path, BROWSER_RECORD_PATH_MAX) {
            return false;
        }
    }
    if !matches!(
        obj.get("state").and_then(Value::as_str),
        Some("progressing" | "completed" | "cancelled" | "interrupted")
    ) {
        return false;
    }
    for key in ["startedAt", "receivedBytes", "totalBytes"] {
        if !obj.get(key).map(data_number).unwrap_or(false) {
            return false;
        }
    }
    if let Some(ended_at) = obj.get("endedAt") {
        if !data_number(ended_at) {
            return false;
        }
    }
    true
}

fn is_browser_download_item_schema(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !is_browser_download_entry_schema(obj) {
        return false;
    }
    for key in ["fileMissing", "active", "resumable"] {
        if let Some(flag) = obj.get(key) {
            if !flag.is_boolean() {
                return false;
            }
        }
    }
    if let Some(speed) = obj.get("speed") {
        if !data_number(speed) {
            return false;
        }
    }
    true
}

/// `isBrowserDownloadItems`: `BrowserDownloadItemsSchema.Check`.
pub fn is_browser_download_items(value: &Value) -> bool {
    let Some(items) = value.as_array() else {
        return false;
    };
    items.len() <= 100 && items.iter().all(is_browser_download_item_schema)
}

fn is_browser_saved_presets_schema(value: &Value) -> bool {
    let Some(items) = value.as_array() else {
        return false;
    };
    items.len() <= crate::apps::desktop::src::shared::browser_user_agent::BROWSER_USER_AGENT_SAVED_PRESETS_MAX
        && items.iter().all(crate::apps::desktop::src::shared::browser_user_agent::is_browser_user_agent_saved_preset)
}

fn is_browser_preferences_schema(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    for key in ["agentControl", "subagentControl", "agentLocalFiles", "askWhereToSave"] {
        if obj.get(key).and_then(Value::as_bool).is_none() {
            return false;
        }
    }
    if !obj
        .get("searchEngine")
        .and_then(Value::as_str)
        .map(is_browser_search_engine)
        .unwrap_or(false)
    {
        return false;
    }
    if !obj.get("autoplay").map(is_browser_autoplay).unwrap_or(false) {
        return false;
    }
    if !obj.get("sound").map(is_browser_sound).unwrap_or(false) {
        return false;
    }
    if !obj.get("defaultZoomFactor").map(is_browser_zoom_factor).unwrap_or(false) {
        return false;
    }
    let Some(custom) = obj.get("customUserAgent") else {
        return false;
    };
    if !custom.is_null() {
        let Some(text) = custom.as_str() else {
            return false;
        };
        if !is_browser_custom_user_agent(text) {
            return false;
        }
    }
    if !obj
        .get("userAgentPresets")
        .map(is_browser_saved_presets_schema)
        .unwrap_or(false)
    {
        return false;
    }
    if let Some(directory) = obj.get("agentDownloadDirectory") {
        let Some(text) = directory.as_str() else {
            return false;
        };
        let units = text.encode_utf16().count();
        if !(1..=4096).contains(&units) {
            return false;
        }
    }
    if let Some(limit) = obj.get("agentDownloadLimitBytes") {
        if !limit.is_null() {
            let Some(number) = limit.as_f64() else {
                return false;
            };
            if !(number.is_finite()
                && number.fract() == 0.0
                && (1.0..=9_007_199_254_740_991.0).contains(&number))
            {
                return false;
            }
        }
    }
    true
}

fn is_browser_agent_download_location(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    if !obj.get("path").map(|v| data_str_max(v, 4096)).unwrap_or(false) {
        return false;
    }
    if obj.get("custom").and_then(Value::as_bool).is_none() {
        return false;
    }
    if obj.get("fallback").and_then(Value::as_bool).is_none() {
        return false;
    }
    matches!(
        obj.get("access").and_then(Value::as_str),
        Some("unknown" | "granted" | "denied")
    )
}

/// `isBrowserDataSnapshot`: `BrowserDataSnapshotSchema.Check`.
pub fn is_browser_data_snapshot(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    let Some(history) = obj.get("history").and_then(Value::as_array) else {
        return false;
    };
    if history.len() > 200 || !history.iter().all(is_browser_history_entry_schema) {
        return false;
    }
    if !obj.get("preferences").map(is_browser_preferences_schema).unwrap_or(false) {
        return false;
    }
    if !obj
        .get("defaultUserAgent")
        .map(|v| data_str_max(v, 2048))
        .unwrap_or(false)
    {
        return false;
    }
    if let Some(location) = obj.get("agentDownloads") {
        if !is_browser_agent_download_location(location) {
            return false;
        }
    }
    true
}

pub const BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT: i64 = 1_024_i64.pow(3);
pub const BROWSER_AGENT_DOWNLOAD_LIMITS: [i64; 4] = [
    100 * 1_024_i64.pow(2),
    500 * 1_024_i64.pow(2),
    1_024_i64.pow(3),
    5 * 1_024_i64.pow(3),
];

const BROWSER_DATA_DOWNLOAD_ID_MAX: usize = 128;
const BROWSER_DATA_DOWNLOAD_ACTIONS: &[&str] = &["open", "show", "pause", "resume", "cancel", "retry"];
const BROWSER_DATA_PATCH_KEYS: &[&str] = &[
    "agentControl",
    "subagentControl",
    "agentLocalFiles",
    "searchEngine",
    "autoplay",
    "sound",
    "askWhereToSave",
    "defaultZoomFactor",
    "customUserAgent",
    "userAgentPresets",
    "agentDownloadDirectory",
    "agentDownloadLimitBytes",
];
const BROWSER_DATA_MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDownloadAction {
    pub id: String,
    pub action: String,
}

/// TS `isBrowserDownloadsWatch`.
pub fn is_browser_downloads_watch(value: &Value) -> bool {
    value.is_boolean()
}

/// TS `isBrowserDownloadId`.
pub fn is_browser_download_id(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| {
            let units = text.encode_utf16().count();
            (1..=BROWSER_DATA_DOWNLOAD_ID_MAX).contains(&units)
        })
        .unwrap_or(false)
}

/// TS `asBrowserDownloadAction`.
pub fn as_browser_download_action(value: &Value) -> Option<BrowserDownloadAction> {
    let record = value.as_object()?;
    if record.len() != 2 {
        return None;
    }
    let id = record.get("id")?.as_str()?;
    let units = id.encode_utf16().count();
    if !(1..=BROWSER_DATA_DOWNLOAD_ID_MAX).contains(&units) {
        return None;
    }
    let action = record.get("action")?.as_str()?;
    if !BROWSER_DATA_DOWNLOAD_ACTIONS.contains(&action) {
        return None;
    }
    Some(BrowserDownloadAction {
        id: id.to_string(),
        action: action.to_string(),
    })
}

/// TS `isBrowserPreferencesPatch`.
pub fn is_browser_preferences_patch(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    if !record
        .keys()
        .all(|key| BROWSER_DATA_PATCH_KEYS.contains(&key.as_str()))
    {
        return false;
    }
    for (key, field) in record {
        let ok = match key.as_str() {
            "agentControl" | "subagentControl" | "agentLocalFiles" | "askWhereToSave" => {
                field.is_boolean()
            }
            "searchEngine" => field
                .as_str()
                .map(is_browser_search_engine)
                .unwrap_or(false),
            "autoplay" => is_browser_autoplay(field),
            "sound" => is_browser_sound(field),
            "defaultZoomFactor" => field
                .as_f64()
                .map(|number| number.is_finite() && (0.5..=2.0).contains(&number))
                .unwrap_or(false),
            "customUserAgent" => {
                field.is_null()
                    || field
                        .as_str()
                        .map(is_browser_custom_user_agent)
                        .unwrap_or(false)
            }
            "userAgentPresets" => {
                is_browser_saved_presets_schema(field)
                    && crate::apps::desktop::src::shared::browser_user_agent::is_browser_user_agent_saved_presets(field)
            }
            "agentDownloadDirectory" => field.is_null(),
            "agentDownloadLimitBytes" => match field {
                Value::Null => true,
                other => other
                    .as_f64()
                    .map(|number| {
                        number.is_finite()
                            && number.fract() == 0.0
                            && (1.0..=BROWSER_DATA_MAX_SAFE_INTEGER).contains(&number)
                    })
                    .unwrap_or(false),
            },
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod browser_data_schema_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_download_action_id_watch_and_limits() {
        assert_eq!(BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT, 1_073_741_824);
        assert_eq!(BROWSER_AGENT_DOWNLOAD_LIMITS.len(), 4);
        assert!(is_browser_downloads_watch(&json!(true)));
        assert!(!is_browser_downloads_watch(&json!("true")));
        assert!(is_browser_download_id(&json!("dl-1")));
        assert!(!is_browser_download_id(&json!("")));
        assert!(!is_browser_download_id(&json!("a".repeat(129))));
        assert_eq!(
            as_browser_download_action(&json!({ "id": "dl-1", "action": "retry" })),
            Some(BrowserDownloadAction {
                id: "dl-1".into(),
                action: "retry".into(),
            })
        );
        assert_eq!(
            as_browser_download_action(&json!({ "id": "dl-1", "action": "delete" })),
            None
        );
        assert_eq!(
            as_browser_download_action(&json!({ "id": "dl-1", "action": "open", "extra": 1 })),
            None
        );
    }

    #[core::prelude::v1::test]
    fn validates_preferences_patch_strictly() {
        assert!(is_browser_preferences_patch(&json!({
            "agentControl": true,
            "defaultZoomFactor": 1.25,
            "agentDownloadDirectory": null,
            "agentDownloadLimitBytes": 1024
        })));
        assert!(!is_browser_preferences_patch(&json!({ "unknown": true })));
        assert!(!is_browser_preferences_patch(&json!({ "defaultZoomFactor": 3.0 })));
        assert!(!is_browser_preferences_patch(&json!({ "agentDownloadDirectory": "/tmp" })));
        assert!(!is_browser_preferences_patch(&json!({ "agentDownloadLimitBytes": 0 })));
        assert!(!is_browser_preferences_patch(&json!({ "agentDownloadLimitBytes": 1.5 })));
    }
}

