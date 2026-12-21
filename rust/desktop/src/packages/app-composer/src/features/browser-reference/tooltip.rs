//! Port of `packages/app-composer/src/features/browser-reference/tooltip.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::attachment::entry::parse_attachment_thumbnail_url;
use crate::packages::app_composer::src::features::browser_reference::time::browser_capture_time;
use crate::packages::app_core::src::lib::browserReference::{BrowserCapture, BrowserCaptureTarget, BrowserReference};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-composer/src/features/browser-reference/tooltip.ts";
pub const TS_LINES: usize = 47;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserReferenceTooltipInfo {
    pub label: String,
    pub reference: Option<BrowserReference>,
    pub capture: Option<BrowserCapture>,
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TooltipNode {
    Line { class_name: String, text: String },
    Image { class_name: String, src: String, alt: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserReferenceTooltipCard {
    pub class_name: String,
    pub children: Vec<TooltipNode>,
}

type TooltipResolver = Box<dyn Fn() -> BrowserReferenceTooltipInfo + Send>;

fn resolvers() -> &'static Mutex<HashMap<u64, TooltipResolver>> {
    static RESOLVERS: OnceLock<Mutex<HashMap<u64, TooltipResolver>>> = OnceLock::new();
    RESOLVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_browser_reference_tooltip(pill_id: u64, resolve: impl Fn() -> BrowserReferenceTooltipInfo + Send + 'static) {
    resolvers().lock().unwrap().insert(pill_id, Box::new(resolve));
}

pub fn clear_browser_reference_tooltip(pill_id: u64) {
    resolvers().lock().unwrap().remove(&pill_id);
}

fn push_line(children: &mut Vec<TooltipNode>, class_name: &str, value: Option<&str>) {
    if let Some(value) = value.filter(|v| !v.is_empty()) {
        children.push(TooltipNode::Line { class_name: class_name.to_string(), text: value.to_string() });
    }
}

pub fn browser_reference_tooltip(
    pill_id: u64,
    fallback_dataset_label: Option<&str>,
    fallback_text_content: Option<&str>,
) -> BrowserReferenceTooltipCard {
    let resolved = resolvers().lock().unwrap().get(&pill_id).map(|r| r());
    let info = resolved.unwrap_or_else(|| BrowserReferenceTooltipInfo {
        label: fallback_dataset_label.or(fallback_text_content).unwrap_or("").to_string(),
        ..Default::default()
    });
    let mut children = Vec::new();
    push_line(&mut children, "mention-tip-name", Some(&info.label));
    if let Some(capture) = &info.capture {
        push_line(&mut children, "mention-tip-browser-source", Some(&capture.page.title));
        push_line(&mut children, "mention-tip-browser-source", Some(&capture.page.url));
        let time = browser_capture_time(&capture.captured_at);
        push_line(&mut children, "mention-tip-browser-source", Some(&time));
        if let BrowserCaptureTarget::Element { tag_name, locator, .. } = &capture.target {
            let target = locator
                .as_ref()
                .and_then(|l| l.selector.as_deref())
                .unwrap_or(tag_name.as_str());
            push_line(&mut children, "mention-tip-browser-target", Some(target));
        }
    }
    let thumbnail = info
        .thumbnail
        .as_ref()
        .and_then(|t| parse_attachment_thumbnail_url(&Value::String(t.clone())));
    if let Some(src) = thumbnail {
        children.push(TooltipNode::Image {
            class_name: "mention-tip-browser-preview".to_string(),
            src,
            alt: info.label.clone(),
        });
    }
    if let Some(reference) = &info.reference {
        push_line(&mut children, "mention-tip-browser-comment", reference.comment.as_deref());
    }
    BrowserReferenceTooltipCard { class_name: "mention-tip-browser".to_string(), children }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn builds_card_from_resolver_or_fallback() {
        clear_browser_reference_tooltip(1);
        let fallback = browser_reference_tooltip(1, Some("Label"), Some("text"));
        assert_eq!(fallback.children, vec![TooltipNode::Line { class_name: "mention-tip-name".into(), text: "Label".into() }]);
        let capture = crate::packages::app_core::src::lib::browserReference::parse_browser_capture(&json!({
            "version": 1, "id": "cap-1", "ordinal": 1, "label": "Example", "capturedAt": "2026-01-01T00:00:00.000Z",
            "page": {"url": "https://example.com", "title": "Example"},
            "target": {"kind": "element", "tagName": "button", "bounds": {"x": 0, "y": 0, "width": 1, "height": 1}},
            "viewport": {"width": 100, "height": 100, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1}
        })).unwrap();
        let reference = crate::packages::app_core::src::lib::browserReference::parse_browser_reference(&json!({
            "id": "ref-1", "captureId": "cap-1", "comment": "look"
        })).unwrap();
        let capture_clone = capture.clone();
        set_browser_reference_tooltip(2, move || BrowserReferenceTooltipInfo {
            label: "Button".into(),
            reference: Some(reference.clone()),
            capture: Some(capture_clone.clone()),
            thumbnail: None,
        });
        let card = browser_reference_tooltip(2, None, None);
        assert_eq!(card.class_name, "mention-tip-browser");
        assert!(card.children.iter().any(|n| matches!(n, TooltipNode::Line { class_name, text } if class_name == "mention-tip-browser-target" && text == "button")));
        assert!(card.children.iter().any(|n| matches!(n, TooltipNode::Line { class_name, text } if class_name == "mention-tip-browser-comment" && text == "look")));
    }
}