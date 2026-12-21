//! Port of `packages/app-components/src/composer/browserReferenceDetails.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composer::browserReferences::BrowserReferenceEditResult;
use crate::packages::app_composer::src::features::attachment::entry::parse_attachment_thumbnail_url;
use crate::packages::app_core::src::lib::browserReference::{
    parse_browser_capture, parse_browser_reference, BrowserCapture, BrowserCaptureTarget, BrowserReference,
};
use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/browserReferenceDetails.ts";
pub const TS_LINES: usize = 45;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReferenceDetailsInput {
    pub reference: Value,
    pub capture: Value,
    pub thumbnail: Option<String>,
    pub read_only: Option<bool>,
    pub can_retry: Option<bool>,
    pub screenshot_state: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReferenceDetailsState {
    pub id: u64,
    pub reference: BrowserReference,
    pub capture: BrowserCapture,
    pub thumbnail: Option<String>,
    pub read_only: bool,
    pub screenshot_state: Option<Value>,
    pub can_retry: bool,
}

pub struct BrowserReferenceDetails {
    pub state: Option<BrowserReferenceDetailsState>,
    next_id: u64,
    last_scope: String,
    resolve: Option<Box<dyn FnOnce(Option<BrowserReferenceEditResult>)>>,
}

impl BrowserReferenceDetails {
    pub fn new(scope: impl Into<String>) -> Self {
        Self { state: None, next_id: 0, last_scope: scope.into(), resolve: None }
    }

    pub fn open(&mut self, input: BrowserReferenceDetailsInput) -> Option<&BrowserReferenceDetailsState> {
        self.close();
        let Some(capture) = parse_browser_capture(&input.capture) else {
            return None;
        };
        let Some(reference) = parse_browser_reference(&input.reference) else {
            return None;
        };
        let thumbnail = input
            .thumbnail
            .as_ref()
            .and_then(|t| parse_attachment_thumbnail_url(&Value::String(t.clone())));
        self.next_id += 1;
        self.state = Some(BrowserReferenceDetailsState {
            id: self.next_id,
            reference,
            capture,
            thumbnail,
            read_only: input.read_only.unwrap_or(false),
            screenshot_state: input.screenshot_state,
            can_retry: input.can_retry.unwrap_or(false),
        });
        self.resolve = Some(Box::new(|_| {}));
        self.state.as_ref()
    }

    pub fn finish(&mut self, id: u64, result: Option<&BrowserReferenceEditResult>) {
        let current = match self.state.take() {
            Some(current) if current.id == id => current,
            Some(other) => {
                self.state = Some(other);
                return;
            }
            None => return,
        };
        let done = self.resolve.take();
        let resolved = if current.read_only || result.is_none() {
            None
        } else {
            let result = result.unwrap();
            let capture_is_region = matches!(current.capture.target, BrowserCaptureTarget::Region { .. });
            Some(BrowserReferenceEditResult {
                comment: result.comment.clone(),
                locate: false,
                retry_screenshot: Some(current.can_retry && result.retry_screenshot == Some(true)),
                include_screenshot: if capture_is_region {
                    Some(true)
                } else {
                    result.include_screenshot.or(current.reference.include_screenshot)
                },
            })
        };
        if let Some(done) = done {
            done(resolved);
        }
    }

    pub fn close(&mut self) {
        if let Some(state) = self.state.as_ref() {
            let id = state.id;
            self.finish(id, None);
        }
    }

    pub fn sync_scope(&mut self, scope: &str) {
        if scope != self.last_scope {
            self.last_scope = scope.to_string();
            self.close();
        }
    }

    pub fn on_scope_dispose(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn capture_json() -> Value {
        json!({
            "version": 1,
            "id": "cap-1",
            "ordinal": 1,
            "label": "Example",
            "capturedAt": "2026-01-01T00:00:00.000Z",
            "page": {"url": "https://example.com", "title": "Example"},
            "target": {"kind": "region", "bounds": {"x": 0, "y": 0, "width": 10, "height": 10}},
            "viewport": {"width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1}
        })
    }

    #[core::prelude::v1::test]
    fn opens_and_finishes_with_region_screenshot_rules() {
        let mut details = BrowserReferenceDetails::new("s1");
        let state = details
            .open(BrowserReferenceDetailsInput {
                reference: json!({"id": "ref-1", "captureId": "cap-1", "includeScreenshot": false}),
                capture: capture_json(),
                thumbnail: None,
                read_only: None,
                can_retry: Some(true),
                screenshot_state: None,
            })
            .unwrap();
        assert_eq!(state.id, 1);
        assert!(!state.read_only);
        let result = BrowserReferenceEditResult {
            comment: "note".into(),
            locate: true,
            retry_screenshot: Some(true),
            include_screenshot: Some(false),
        };
        details.finish(1, Some(&result));
        assert!(details.state.is_none());
        let mut details2 = BrowserReferenceDetails::new("s1");
        let received = std::sync::Arc::new(std::sync::Mutex::new(None)); let received_slot = received.clone();
        details2.open(BrowserReferenceDetailsInput {
            reference: json!({"id": "ref-1", "captureId": "cap-1"}),
            capture: capture_json(),
            thumbnail: None,
            read_only: None,
            can_retry: Some(true),
            screenshot_state: None,
        });
        details2.resolve = Some(Box::new(move |value| { *received_slot.lock().unwrap() = value.map(|v| v.include_screenshot); }));
        details2.finish(1, Some(&result));
        assert_eq!(*received.lock().unwrap(), Some(Some(true)));
        assert!(details2.open(BrowserReferenceDetailsInput {
            reference: json!({"id": "bad"}),
            capture: capture_json(),
            thumbnail: None,
            read_only: None,
            can_retry: None,
            screenshot_state: None,
        }).is_none());
        details2.sync_scope("s2");
        assert!(details2.state.is_none());
    }
}