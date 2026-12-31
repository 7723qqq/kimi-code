//! Port of `packages/app-core/src/browserReference.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

pub const TS_SOURCE: &str = "packages/app-core/src/browserReference.ts";
pub const TS_LINES: usize = 153;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReference {
    pub id: String,
    pub captureId: String,
    pub comment: String,
    pub includeScreenshot: bool,
}

impl BrowserReference {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), json!(self.id));
        out.insert("captureId".into(), json!(self.captureId));
        if !self.comment.is_empty() {
            out.insert("comment".into(), json!(self.comment));
        }
        if !self.includeScreenshot {
            out.insert("includeScreenshot".into(), json!(false));
        }
        Value::Object(out)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserCaptureRect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserCapture {
    pub version: Value,
    pub id: String,
    pub bindingId: String,
    pub ordinal: f64,
    pub label: String,
    pub capturedAt: String,
    pub page: Value,
    pub target: Value,
    pub viewport: Value,
    pub width: f64,
    pub height: f64,
    pub scrollX: f64,
    pub scrollY: f64,
    pub zoomFactor: f64,
    pub devicePixelRatio: f64,
    pub screenshot: Value,
    pub attachmentId: String,
    pub crop: BrowserCaptureRect,
    pub pixelWidth: f64,
    pub pixelHeight: f64,
}

impl BrowserCapture {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("version".into(), json!(1));
        out.insert("id".into(), json!(self.id));
        if !self.bindingId.is_empty() {
            out.insert("bindingId".into(), json!(self.bindingId));
        }
        out.insert("ordinal".into(), json!(self.ordinal));
        out.insert("label".into(), json!(self.label));
        out.insert("capturedAt".into(), json!(self.capturedAt));
        out.insert("page".into(), self.page.clone());
        out.insert("target".into(), self.target.clone());
        out.insert("viewport".into(), self.viewport.clone());
        if self.screenshot.is_object() {
            out.insert("screenshot".into(), self.screenshot.clone());
        }
        Value::Object(out)
    }
}
pub type BrowserCaptureTarget = Value;

pub fn browserCaptureBindingId(capture: &BrowserCapture) -> String {
    if capture.bindingId.is_empty() { capture.id.clone() } else { capture.bindingId.clone() }
}

pub fn isBrowserReferenceId(value: &Value) -> bool {
    let Some(text) = value.as_str() else { return false; };
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 || !bytes[0].is_ascii_alphanumeric() { return false; }
    bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

fn is_record(value: &Value) -> Option<&Map<String, Value>> { value.as_object() }

fn valid_text(value: Option<&Value>, max: usize) -> bool {
    value.and_then(Value::as_str).is_some_and(|s| s.len() <= max)
}
fn valid_optional_text(entry: &Map<String, Value>, key: &str, max: usize) -> bool {
    match entry.get(key) { None => true, Some(v) => valid_text(Some(v), max) }
}
fn valid_number(value: Option<&Value>, min: f64, max: f64) -> bool {
    value.and_then(Value::as_f64).is_some_and(|n| n.is_finite() && n >= min && n <= max)
}

fn record(value: &Value) -> Option<&Map<String, Value>> {
    is_record(value)
}

fn text(value: Option<&Value>, max: usize) -> bool {
    valid_text(value, max)
}

fn number(value: Option<&Value>, min: f64, max: f64) -> bool {
    valid_number(value, min, max)
}

fn optional_text(entry: &Map<String, Value>, key: &str, max: usize) -> bool {
    valid_optional_text(entry, key, max)
}

fn parse_rect(value: &Value) -> Option<BrowserCaptureRect> {
    let record = is_record(value)?;
    if !valid_number(record.get("x"), -1_000_000.0, 1_000_000.0) || !valid_number(record.get("y"), -1_000_000.0, 1_000_000.0)
        || !valid_number(record.get("width"), 0.01, 1_000_000.0) || !valid_number(record.get("height"), 0.01, 1_000_000.0) { return None; }
    Some(BrowserCaptureRect { x: record["x"].as_f64()?, y: record["y"].as_f64()?, width: record["width"].as_f64()?, height: record["height"].as_f64()? })
}

fn valid_attribute_key(key: &str) -> bool {
    if key.len() > 128 { return false; }
    if matches!(key, "id" | "class" | "href" | "target" | "src" | "alt" | "type" | "name" | "placeholder" | "disabled" | "readonly") { return true; }
    key.strip_prefix("data-").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-')))
}

fn parse_target(value: &Value) -> Option<Value> {
    let record = is_record(value)?;
    let bounds = parse_rect(record.get("bounds")?)?;
    let bounds_value = json!({ "x": bounds.x, "y": bounds.y, "width": bounds.width, "height": bounds.height });
    match record.get("kind").and_then(Value::as_str) {
        Some("region") => Some(json!({ "kind": "region", "bounds": bounds_value })),
        Some("element") => {
            let tag = record.get("tagName").and_then(Value::as_str)?;
            if tag.is_empty() || tag.len() > 128 || !valid_optional_text(record, "role", 128)
                || !valid_optional_text(record, "accessibleName", 2_000) || !valid_optional_text(record, "text", 4_000) { return None; }
            let mut out = Map::new();
            out.insert("kind".into(), json!("element"));
            out.insert("tagName".into(), json!(tag));
            if let Some(attributes) = record.get("attributes") {
                let attrs = is_record(attributes)?;
                if attrs.len() > 128 { return None; }
                let mut total = 0usize;
                let mut copied = Map::new();
                for (key, entry) in attrs {
                    let text = entry.as_str()?;
                    if !valid_attribute_key(key) || text.len() > 4096 { return None; }
                    total += key.len() + text.len();
                    if total > 32768 { return None; }
                    copied.insert(key.clone(), json!(text));
                }
                out.insert("attributes".into(), Value::Object(copied));
            }
            if let Some(flag) = record.get("attributesTruncated") {
                let b = flag.as_bool()?;
                out.insert("attributesTruncated".into(), json!(b));
            }
            if let Some(locator_value) = record.get("locator") {
                let locator = is_record(locator_value)?;
                if !valid_optional_text(locator, "selector", 4_096) || !valid_optional_text(locator, "xpath", 4_096) { return None; }
                let mut loc = Map::new();
                if let Some(v) = locator.get("xpath") { loc.insert("xpath".into(), v.clone()); }
                if let Some(v) = locator.get("selector") { loc.insert("selector".into(), v.clone()); }
                if let Some(frame_path) = locator.get("framePath") {
                    let arr = frame_path.as_array()?;
                    if arr.len() > 16 || !arr.iter().all(|f| f.as_str().is_some_and(|s| s.len() <= 4096)) { return None; }
                    loc.insert("framePath".into(), frame_path.clone());
                }
                out.insert("locator".into(), Value::Object(loc));
            }
            for key in ["role", "accessibleName", "text"] { if let Some(v) = record.get(key) { out.insert(key.into(), v.clone()); } }
            out.insert("bounds".into(), bounds_value);
            Some(Value::Object(out))
        }
        _ => None,
    }
}

pub fn parseBrowserReference(value: &Value) -> Option<BrowserReference> {
    let record = is_record(value)?;
    let id = record.get("id")?;
    let capture_id = record.get("captureId")?;
    if !isBrowserReferenceId(id) || !isBrowserReferenceId(capture_id) || !valid_optional_text(record, "comment", 10_000) { return None; }
    let include = match record.get("includeScreenshot") { None => true, Some(v) => v.as_bool()? };
    Some(BrowserReference { id: id.as_str()?.to_string(), captureId: capture_id.as_str()?.to_string(), comment: record.get("comment").and_then(Value::as_str).unwrap_or("").to_string(), includeScreenshot: include })
}

fn valid_iso_timestamp(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 24 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'.' || b[23] != b'Z' { return false; }
    if !b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19 | 23) || c.is_ascii_digit()) { return false; }
    let num = |a: usize, z: usize| value[a..z].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19)) else { return false; };
    if year < 1 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 { return false; }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, 4 | 6 | 9 | 11 => 30, 2 => if leap { 29 } else { 28 }, _ => 0 };
    day >= 1 && day <= days
}

pub fn parseBrowserCapture(value: &Value) -> Option<BrowserCapture> {
    let record = is_record(value)?;
    if let Some(binding) = record.get("bindingId") { if !isBrowserReferenceId(binding) { return None; } }
    if record.get("version").and_then(Value::as_f64) != Some(1.0) { return None; }
    let id = record.get("id")?;
    if !isBrowserReferenceId(id) { return None; }
    let ordinal = record.get("ordinal").and_then(Value::as_f64)?;
    if !(1.0..=1_000_000.0).contains(&ordinal) || ordinal.fract() != 0.0 { return None; }
    let label = record.get("label").and_then(Value::as_str)?;
    if label.is_empty() || label.len() > 256 { return None; }
    let captured_at = record.get("capturedAt").and_then(Value::as_str)?;
    if captured_at.len() > 64 || !valid_iso_timestamp(captured_at) { return None; }
    let page = is_record(record.get("page")?)?;
    let url = page.get("url").and_then(Value::as_str)?;
    let title = page.get("title").and_then(Value::as_str)?;
    if url.len() > 32_768 || title.len() > 1_024 { return None; }
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https" | "file") { return None; }
    let target = parse_target(record.get("target")?)?;
    let viewport = is_record(record.get("viewport")?)?;
    let width = viewport.get("width").and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= 1.0 && *n <= 1_000_000.0)?;
    let height = viewport.get("height").and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= 1.0 && *n <= 1_000_000.0)?;
    let scroll_x = viewport.get("scrollX").and_then(Value::as_f64).filter(|n| n.is_finite() && n.abs() <= 1_000_000.0)?;
    let scroll_y = viewport.get("scrollY").and_then(Value::as_f64).filter(|n| n.is_finite() && n.abs() <= 1_000_000.0)?;
    let zoom = viewport.get("zoomFactor").and_then(Value::as_f64).filter(|n| n.is_finite() && (0.01..=64.0).contains(n))?;
    let dpr = viewport.get("devicePixelRatio").and_then(Value::as_f64).filter(|n| n.is_finite() && (0.01..=64.0).contains(n))?;
    let mut screenshot = Value::Null;
    let mut attachment_id = String::new();
    let mut crop = BrowserCaptureRect::default();
    let mut pixel_width = 0.0;
    let mut pixel_height = 0.0;
    if let Some(raw_value) = record.get("screenshot") {
        let raw = is_record(raw_value)?;
        let att = raw.get("attachmentId")?;
        if !isBrowserReferenceId(att) { return None; }
        let pw = raw.get("pixelWidth").and_then(Value::as_f64).filter(|n| n.is_finite() && (1.0..=32_768.0).contains(n) && n.fract() == 0.0)?;
        let ph = raw.get("pixelHeight").and_then(Value::as_f64).filter(|n| n.is_finite() && (1.0..=32_768.0).contains(n) && n.fract() == 0.0)?;
        let rect = parse_rect(raw.get("crop")?)?;
        if rect.x < 0.0 || rect.y < 0.0 || rect.x + rect.width > width + 1.0 || rect.y + rect.height > height + 1.0 { return None; }
        attachment_id = att.as_str()?.to_string();
        crop = rect.clone();
        pixel_width = pw; pixel_height = ph;
        screenshot = json!({ "attachmentId": attachment_id, "crop": { "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height }, "pixelWidth": pw, "pixelHeight": ph });
    }
    Some(BrowserCapture {
        version: json!(1), id: id.as_str()?.to_string(), bindingId: record.get("bindingId").and_then(Value::as_str).unwrap_or("").to_string(),
        ordinal, label: label.to_string(), capturedAt: captured_at.to_string(),
        page: json!({ "url": url, "title": title }), target,
        viewport: json!({ "width": width, "height": height, "scrollX": scroll_x, "scrollY": scroll_y, "zoomFactor": zoom, "devicePixelRatio": dpr }),
        width, height, scrollX: scroll_x, scrollY: scroll_y, zoomFactor: zoom, devicePixelRatio: dpr,
        screenshot, attachmentId: attachment_id, crop, pixelWidth: pixel_width, pixelHeight: pixel_height,
    })
}

pub fn removedBrowserCaptureBindings(previous: &[BrowserCapture], current: &[BrowserCapture]) -> Vec<BrowserCapture> {
    let remaining: std::collections::HashSet<String> = current.iter().map(browserCaptureBindingId).collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for capture in previous {
        let binding = browserCaptureBindingId(capture);
        if !remaining.contains(&binding) && seen.insert(binding) { out.push(capture.clone()); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_ids_and_parses_reference() {
        assert!(isBrowserReferenceId(&json!("cap-1_a")));
        assert!(!isBrowserReferenceId(&json!("-bad")));
        assert!(!isBrowserReferenceId(&json!("")));
        let reference = parseBrowserReference(&json!({"id":"r1","captureId":"c1","comment":"hi"}));
        assert_eq!(reference, Some(BrowserReference { id: "r1".into(), captureId: "c1".into(), comment: "hi".into(), includeScreenshot: true }));
        assert!(parseBrowserReference(&json!({"id":"r1","captureId":"c1","includeScreenshot":"yes"})).is_none());
        assert!(parseBrowserReference(&json!({"id":"r 1","captureId":"c1"})).is_none());
    }

    #[core::prelude::v1::test]
    fn parses_capture_and_tracks_removed_bindings() {
        let value = json!({
            "version": 1, "id": "c1", "ordinal": 2, "label": "Shot",
            "capturedAt": "2024-02-29T12:34:56.789Z",
            "page": { "url": "https://example.test/path", "title": "Example" },
            "target": { "kind": "element", "tagName": "button", "attributes": {"id":"go","data-x":"1"}, "locator": {"selector": "#go", "framePath": ["0"]}, "bounds": {"x": 1.5, "y": 2.5, "width": 20, "height": 10} },
            "viewport": { "width": 800, "height": 600, "scrollX": 0, "scrollY": 5, "zoomFactor": 1, "devicePixelRatio": 2 },
            "screenshot": { "attachmentId": "att1", "crop": {"x": 0, "y": 0, "width": 100, "height": 50}, "pixelWidth": 200, "pixelHeight": 100 },
        });
        let capture = parseBrowserCapture(&value).unwrap();
        assert_eq!(capture.id, "c1");
        assert_eq!(capture.target["tagName"], "button");
        assert_eq!(capture.attachmentId, "att1");
        assert_eq!(browserCaptureBindingId(&capture), "c1");
        let mut bad = value.clone(); bad["capturedAt"] = json!("2023-02-29T12:34:56.789Z");
        assert!(parseBrowserCapture(&bad).is_none());
        let mut bad_attr = value.clone(); bad_attr["target"]["attributes"] = json!({"onclick": "x"});
        assert!(parseBrowserCapture(&bad_attr).is_none());
        let mut region = value.clone(); region["target"] = json!({"kind": "region", "bounds": {"x": 0, "y": 0, "width": 5, "height": 5}});
        region["screenshot"] = Value::Null; region.as_object_mut().unwrap().remove("screenshot"); region["id"] = json!("c2");
        let region_capture = parseBrowserCapture(&region).unwrap();
        assert_eq!(region_capture.target["kind"], "region");
        let removed = removedBrowserCaptureBindings(&[capture.clone(), region_capture.clone()], &[capture.clone()]);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].id, "c2");
    }
}