//! Ported from packages/app-core/src/browserReference.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Map, Value};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BrowserReference {
    pub id: String,
    pub capture_id: String,
    pub comment: Option<String>,
    pub include_screenshot: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrowserCaptureRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCaptureLocator {
    pub xpath: Option<String>,
    pub selector: Option<String>,
    pub frame_path: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BrowserCaptureTarget {
    Region {
        bounds: BrowserCaptureRect,
    },
    Element {
        tag_name: String,
        attributes: Option<Map<String, Value>>,
        attributes_truncated: Option<bool>,
        role: Option<String>,
        accessible_name: Option<String>,
        text: Option<String>,
        locator: Option<BrowserCaptureLocator>,
        bounds: BrowserCaptureRect,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCapturePage {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCaptureViewport {
    pub width: f64,
    pub height: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub zoom_factor: f64,
    pub device_pixel_ratio: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCaptureScreenshot {
    pub attachment_id: String,
    pub crop: BrowserCaptureRect,
    pub pixel_width: i64,
    pub pixel_height: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCapture {
    pub version: i64,
    pub id: String,
    pub binding_id: Option<String>,
    pub ordinal: i64,
    pub label: String,
    pub captured_at: String,
    pub page: BrowserCapturePage,
    pub target: BrowserCaptureTarget,
    pub viewport: BrowserCaptureViewport,
    pub screenshot: Option<BrowserCaptureScreenshot>,
}

pub fn browser_capture_binding_id(capture: &BrowserCapture) -> String {
    capture.binding_id.clone().unwrap_or_else(|| capture.id.clone())
}

pub fn is_browser_reference_id(value: &Value) -> bool {
    let Some(s) = value.as_str() else {
        return false;
    };
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    s.len() <= 128
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn is_text(value: &Value, max: usize) -> bool {
    value.as_str().map(|s| s.len() <= max).unwrap_or(false)
}

fn is_number(value: &Value, min: f64, max: f64) -> bool {
    value
        .as_f64()
        .map(|n| n.is_finite() && n >= min && n <= max)
        .unwrap_or(false)
}

fn optional_text(value: &Value, key: &str, max: usize) -> Option<bool> {
    match value.get(key) {
        None => Some(true),
        Some(v) => Some(is_text(v, max)),
    }
}

fn parse_rect(value: Option<&Value>) -> Option<BrowserCaptureRect> {
    let value = value?;
    if !is_record(value) {
        return None;
    }
    let x = value.get("x")?;
    let y = value.get("y")?;
    let width = value.get("width")?;
    let height = value.get("height")?;
    if !is_number(x, -1_000_000.0, 1_000_000.0)
        || !is_number(y, -1_000_000.0, 1_000_000.0)
        || !is_number(width, 0.01, 1_000_000.0)
        || !is_number(height, 0.01, 1_000_000.0)
    {
        return None;
    }
    Some(BrowserCaptureRect {
        x: x.as_f64()?,
        y: y.as_f64()?,
        width: width.as_f64()?,
        height: height.as_f64()?,
    })
}

fn valid_attr_key(key: &str) -> bool {
    matches!(
        key,
        "id" | "class" | "href" | "target" | "src" | "alt" | "type" | "name" | "placeholder"
            | "disabled" | "readonly"
    ) || (key.starts_with("data-")
        && key.len() > 5
        && key[5..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ':' || c == '-'))
}

fn parse_target(value: Option<&Value>) -> Option<BrowserCaptureTarget> {
    let value = value?;
    if !is_record(value) {
        return None;
    }
    let bounds = parse_rect(value.get("bounds"))?;
    match value.get("kind").and_then(Value::as_str) {
        Some("region") => Some(BrowserCaptureTarget::Region { bounds }),
        Some("element") => {
            let tag = value.get("tagName").and_then(Value::as_str)?;
            if tag.is_empty() || tag.len() > 128 {
                return None;
            }
            if !optional_text(value, "role", 128).unwrap_or(false)
                || !optional_text(value, "accessibleName", 2_000).unwrap_or(false)
                || !optional_text(value, "text", 4_000).unwrap_or(false)
            {
                return None;
            }
            let attributes = match value.get("attributes") {
                None => None,
                Some(raw) => {
                    let obj = raw.as_object()?;
                    if obj.len() > 128 {
                        return None;
                    }
                    let mut total = 0usize;
                    for (key, entry) in obj {
                        let entry_str = entry.as_str()?;
                        if key.len() > 128
                            || !valid_attr_key(key)
                            || entry_str.len() > 4096
                        {
                            return None;
                        }
                        total += key.len() + entry_str.len();
                    }
                    if total > 32_768 {
                        return None;
                    }
                    Some(obj.clone())
                }
            };
            let attributes_truncated = match value.get("attributesTruncated") {
                None => None,
                Some(v) => Some(v.as_bool()?),
            };
            let locator = match value.get("locator") {
                None => None,
                Some(raw) => {
                    let loc = raw.as_object()?;
                    if !optional_text(raw, "selector", 4096).unwrap_or(false)
                        || !optional_text(raw, "xpath", 4096).unwrap_or(false)
                    {
                        return None;
                    }
                    let frame_path = match loc.get("framePath") {
                        None => None,
                        Some(v) => {
                            let arr = v.as_array()?;
                            if arr.len() > 16 || !arr.iter().all(|f| is_text(f, 4096)) {
                                return None;
                            }
                            Some(
                                arr.iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_string)
                                    .collect(),
                            )
                        }
                    };
                    Some(BrowserCaptureLocator {
                        xpath: loc.get("xpath").and_then(Value::as_str).map(str::to_string),
                        selector: loc
                            .get("selector")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        frame_path,
                    })
                }
            };
            Some(BrowserCaptureTarget::Element {
                tag_name: tag.to_string(),
                attributes,
                attributes_truncated,
                role: value.get("role").and_then(Value::as_str).map(str::to_string),
                accessible_name: value
                    .get("accessibleName")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                text: value.get("text").and_then(Value::as_str).map(str::to_string),
                locator,
                bounds,
            })
        }
        _ => None,
    }
}

pub fn parse_browser_reference(value: &Value) -> Option<BrowserReference> {
    if !is_record(value) {
        return None;
    }
    let id = value.get("id")?;
    let capture_id = value.get("captureId")?;
    if !is_browser_reference_id(id) || !is_browser_reference_id(capture_id) {
        return None;
    }
    if !optional_text(value, "comment", 10_000).unwrap_or(false) {
        return None;
    }
    let include_screenshot = match value.get("includeScreenshot") {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    Some(BrowserReference {
        id: id.as_str()?.to_string(),
        capture_id: capture_id.as_str()?.to_string(),
        comment: value.get("comment").and_then(Value::as_str).map(str::to_string),
        include_screenshot,
    })
}

fn is_leap_year(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn is_iso_timestamp(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 24 {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        if b[range.clone()].iter().all(|c| c.is_ascii_digit()) {
            Some(value[range].parse().ok()?)
        } else {
            None
        }
    };
    let Some(year) = digits(0..4) else { return false };
    let Some(month) = digits(5..7) else { return false };
    let Some(day) = digits(8..10) else { return false };
    let Some(hour) = digits(11..13) else { return false };
    let Some(minute) = digits(14..16) else { return false };
    let Some(second) = digits(17..19) else { return false };
    if b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'.' || b[23] != b'Z' {
        return false;
    }
    if !digits(20..23).is_some() {
        return false;
    }
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return false;
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day >= 1 && day <= max_day
}

fn valid_url(url: &str) -> bool {
    if url.len() > 32_768 {
        return false;
    }
    if let Some(rest) = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) {
        return !rest.is_empty() && !rest.starts_with('/');
    }
    if let Some(rest) = url.strip_prefix("file:") {
        return !rest.is_empty();
    }
    false
}

pub fn parse_browser_capture(value: &Value) -> Option<BrowserCapture> {
    if !is_record(value) {
        return None;
    }
    if let Some(binding) = value.get("bindingId") {
        if !is_browser_reference_id(binding) {
            return None;
        }
    }
    if value.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }
    let id = value.get("id")?;
    if !is_browser_reference_id(id) {
        return None;
    }
    let ordinal = value.get("ordinal")?;
    let ordinal_f = ordinal.as_f64()?;
    if !is_number(ordinal, 1.0, 1_000_000.0) || !NumberIsInteger::check(ordinal_f) {
        return None;
    }
    let label = value.get("label").and_then(Value::as_str)?;
    if label.is_empty() || label.len() > 256 {
        return None;
    }
    let captured_at = value.get("capturedAt").and_then(Value::as_str)?;
    if captured_at.len() > 64 || !is_iso_timestamp(captured_at) {
        return None;
    }
    let page = value.get("page")?;
    let url = page.get("url").and_then(Value::as_str)?;
    let title = page.get("title").and_then(Value::as_str)?;
    if title.len() > 1024 || !valid_url(url) {
        return None;
    }
    let target = parse_target(value.get("target"))?;
    let viewport = value.get("viewport")?;
    if !is_record(viewport) {
        return None;
    }
    let width = viewport.get("width")?;
    let height = viewport.get("height")?;
    let scroll_x = viewport.get("scrollX")?;
    let scroll_y = viewport.get("scrollY")?;
    let zoom = viewport.get("zoomFactor")?;
    let dpr = viewport.get("devicePixelRatio")?;
    if !is_number(width, 1.0, 1_000_000.0)
        || !is_number(height, 1.0, 1_000_000.0)
        || !is_number(scroll_x, -1_000_000.0, 1_000_000.0)
        || !is_number(scroll_y, -1_000_000.0, 1_000_000.0)
        || !is_number(zoom, 0.01, 64.0)
        || !is_number(dpr, 0.01, 64.0)
    {
        return None;
    }
    let vp_width = width.as_f64()?;
    let vp_height = height.as_f64()?;
    let screenshot = match value.get("screenshot") {
        None => None,
        Some(raw) => {
            if !is_record(raw) {
                return None;
            }
            let attachment_id = raw.get("attachmentId")?;
            if !is_browser_reference_id(attachment_id) {
                return None;
            }
            let pw = raw.get("pixelWidth")?;
            let ph = raw.get("pixelHeight")?;
            let pwf = pw.as_f64()?;
            let phf = ph.as_f64()?;
            if !is_number(pw, 1.0, 32_768.0)
                || !is_number(ph, 1.0, 32_768.0)
                || !NumberIsInteger::check(pwf)
                || !NumberIsInteger::check(phf)
            {
                return None;
            }
            let crop = parse_rect(raw.get("crop"))?;
            if crop.x < 0.0
                || crop.y < 0.0
                || crop.x + crop.width > vp_width + 1.0
                || crop.y + crop.height > vp_height + 1.0
            {
                return None;
            }
            Some(BrowserCaptureScreenshot {
                attachment_id: attachment_id.as_str()?.to_string(),
                crop,
                pixel_width: pwf as i64,
                pixel_height: phf as i64,
            })
        }
    };
    Some(BrowserCapture {
        version: 1,
        id: id.as_str()?.to_string(),
        binding_id: value
            .get("bindingId")
            .and_then(Value::as_str)
            .map(str::to_string),
        ordinal: ordinal_f as i64,
        label: label.to_string(),
        captured_at: captured_at.to_string(),
        page: BrowserCapturePage {
            url: url.to_string(),
            title: title.to_string(),
        },
        target,
        viewport: BrowserCaptureViewport {
            width: vp_width,
            height: vp_height,
            scroll_x: scroll_x.as_f64()?,
            scroll_y: scroll_y.as_f64()?,
            zoom_factor: zoom.as_f64()?,
            device_pixel_ratio: dpr.as_f64()?,
        },
        screenshot,
    })
}

struct NumberIsInteger;
impl NumberIsInteger {
    fn check(v: f64) -> bool {
        v.is_finite() && v.fract() == 0.0
    }
}

pub fn removed_browser_capture_bindings(
    previous: &[BrowserCapture],
    current: &[BrowserCapture],
) -> Vec<BrowserCapture> {
    let remaining: std::collections::HashSet<String> =
        current.iter().map(browser_capture_binding_id).collect();
    let mut removed: Vec<(String, BrowserCapture)> = Vec::new();
    for capture in previous {
        let key = browser_capture_binding_id(capture);
        if let Some(existing) = removed.iter_mut().find(|(k, _)| *k == key) {
            existing.1 = capture.clone();
        } else {
            removed.push((key, capture.clone()));
        }
    }
    removed
        .into_iter()
        .filter(|(key, _)| !remaining.contains(key))
        .map(|(_, capture)| capture)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn reference_id_and_reference_validation() {
        assert!(is_browser_reference_id(&json!("a1_-")));
        assert!(!is_browser_reference_id(&json!("-bad")));
        assert!(!is_browser_reference_id(&json!("")));
        let r = parse_browser_reference(&json!({"id":"c1","captureId":"cap1","comment":"hi","includeScreenshot":true})).unwrap();
        assert_eq!(r.capture_id, "cap1");
        assert_eq!(r.include_screenshot, Some(true));
        assert!(parse_browser_reference(&json!({"id":"c1","captureId":"cap1","includeScreenshot":1})).is_none());
    }

    fn base_capture() -> Value {
        json!({
            "version": 1, "id": "cap", "ordinal": 1, "label": "Page", "capturedAt": "2026-01-02T03:04:05.678Z",
            "page": {"url": "https://example.com/a", "title": "T"},
            "target": {"kind": "region", "bounds": {"x": 0, "y": 0, "width": 10, "height": 10}},
            "viewport": {"width": 100, "height": 80, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 2}
        })
    }

    #[core::prelude::v1::test]
    fn capture_validation_and_binding_removal() {
        let v = base_capture();
        let c = parse_browser_capture(&v).unwrap();
        assert_eq!(browser_capture_binding_id(&c), "cap");
        let mut bad = v.clone();
        bad["page"]["url"] = json!("javascript:alert(1)");
        assert!(parse_browser_capture(&bad).is_none());
        let mut bad_ts = v.clone();
        bad_ts["capturedAt"] = json!("2026-02-30T03:04:05.678Z");
        assert!(parse_browser_capture(&bad_ts).is_none());
        let mut elem = v.clone();
        elem["target"] = json!({"kind":"element","tagName":"DIV","attributes":{"class":"x","data-a":"y"},"bounds":{"x":0,"y":0,"width":10,"height":10}});
        assert!(matches!(parse_browser_capture(&elem).unwrap().target, BrowserCaptureTarget::Element { .. }));
        elem["target"]["attributes"] = json!({"onclick":"x"});
        assert!(parse_browser_capture(&elem).is_none());
        let mut cur = c.clone();
        cur.binding_id = Some("cap2".into());
        cur.ordinal = 2;
        let other = parse_browser_capture(&base_capture()).unwrap();
        let removed = removed_browser_capture_bindings(&[c, other], &[cur]);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].id, "cap");
    }
}