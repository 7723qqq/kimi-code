//! Port of apps/desktop/src/shared/browser-annotation-details.ts.

use serde_json::{Map, Value};

use super::browser_data::{parse_browser_capture, BrowserCaptureData};

pub const ANNOTATION_DETAIL_LABELS: [&str; 29] = [
    "annotation",
    "classes",
    "geometry",
    "semantics",
    "data",
    "source",
    "pageTitle",
    "url",
    "capturedAt",
    "viewport",
    "width",
    "height",
    "zoom",
    "pixelRatio",
    "size",
    "position",
    "copy",
    "insert",
    "more",
    "less",
    "items",
    "item",
    "base",
    "interaction",
    "responsive",
    "theme",
    "truncated",
    "copied",
    "copyFailed",
];

#[derive(Clone, Debug)]
pub struct BrowserAnnotationDetails {
    pub capture: BrowserCaptureData,
    pub labels: Map<String, Value>,
    pub locale: String,
}

fn valid_locale_tag(locale: &str) -> bool {
    let bytes = locale.as_bytes();
    if !(2..=32).contains(&bytes.len()) {
        return false;
    }
    if !bytes.iter().all(|b| b.is_ascii_alphabetic() || *b == b'-') {
        return false;
    }
    let mut parts = locale.split('-');
    let Some(first) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    for part in parts {
        if part.is_empty() || part.len() > 8 {
            return false;
        }
        let alpha = part.bytes().all(|b| b.is_ascii_alphabetic());
        let digit = part.bytes().all(|b| b.is_ascii_digit());
        if !(alpha || (part.len() == 3 && digit)) {
            return false;
        }
    }
    true
}

pub fn parse_browser_annotation_details(value: &Value) -> Option<BrowserAnnotationDetails> {
    let object = value.as_object()?;
    let capture = parse_browser_capture(object.get("capture")?, "")?;
    let locale = object.get("locale")?.as_str()?;
    if !valid_locale_tag(locale) {
        return None;
    }
    let labels_object = object.get("labels")?.as_object()?;
    let mut labels = Map::new();
    for label in ANNOTATION_DETAIL_LABELS {
        let text = labels_object.get(label)?.as_str()?;
        if text.encode_utf16().count() > 256 {
            return None;
        }
        labels.insert(label.to_string(), Value::String(text.to_string()));
    }
    Some(BrowserAnnotationDetails {
        capture,
        labels,
        locale: locale.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map, Value};

    fn capture_json() -> Value {
        json!({
            "version": 1, "id": "br_1", "ordinal": 1, "label": "capture",
            "capturedAt": "2026-12-20T00:00:00.000Z",
            "page": {"url": "https://example.com", "title": "Example"},
            "target": {"kind": "element", "tagName": "div", "bounds": {"x": 0, "y": 0, "width": 10, "height": 10}},
            "viewport": {"width": 100, "height": 100, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1}
        })
    }

    fn labels_json() -> Value {
        let mut map = Map::new();
        for label in ANNOTATION_DETAIL_LABELS {
            map.insert(label.to_string(), Value::String(format!("L:{label}")));
        }
        Value::Object(map)
    }

    #[core::prelude::v1::test]
    fn parses_details_with_capture_locale_and_all_labels() {
        let details = parse_browser_annotation_details(&json!({
            "capture": capture_json(),
            "labels": labels_json(),
            "locale": "zh-CN"
        }))
        .unwrap();
        assert_eq!(details.locale, "zh-CN");
        assert_eq!(details.labels.len(), 29);
        assert_eq!(details.capture.id, "br_1");
    }

    #[core::prelude::v1::test]
    fn rejects_bad_locale_missing_label_and_bad_capture() {
        assert!(parse_browser_annotation_details(&json!({
            "capture": capture_json(), "labels": labels_json(), "locale": "not a locale"
        }))
        .is_none());
        let mut labels = labels_json();
        labels.as_object_mut().unwrap().remove("url");
        assert!(parse_browser_annotation_details(&json!({
            "capture": capture_json(), "labels": labels, "locale": "en-US"
        }))
        .is_none());
        assert!(parse_browser_annotation_details(&json!({
            "capture": {"version": 2}, "labels": labels_json(), "locale": "en-US"
        }))
        .is_none());
    }
}