//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptView.vue` (58 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserReceiptView.vue";
pub const TS_LINES: usize = 58;

pub const TS_FUNCTIONS: &[&str] = &["noteKey", "noteLabel", "scaleMarks"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub sessionId: String,
    pub receiptId: String,
}

pub fn note_key(state: &str) -> &'static str {
    if state == "unsupported" {
        "tools.browser.detail.receiptDesktopOnly"
    } else {
        "tools.browser.detail.receiptMissing"
    }
}

pub fn note_label(state: &str) -> String {
    tr_en(note_key(state))
}


use crate::packages::app_components::src::chat::tool_calls::browserReceipts::{
    BrowserReceiptReader, BrowserReceiptState as ReceiptLoadState, BrowserReceiptView as ReceiptLoader,
};
use crate::packages::app_i18n::src::i18n::Locale;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserReceiptViewEvent {
    OpenMedia { url: String, mime_type: String },
}

pub fn note_label_for(state: &str, locale: Locale) -> String {
    i18n::t(locale, note_key(state)).to_string()
}

pub fn browser_receipt_view_el(
    state: &str,
    receipt_id: &str,
    locale: Locale,
    th: Theme,
) -> Div {
    let text = match state {
        "unsupported" | "missing" => note_label_for(state, locale),
        _ if !receipt_id.is_empty() => receipt_id.to_string(),
        _ => note_label_for("missing", locale),
    };
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(10.))
        .py(px(6.))
        .text_size(px(11.))
        .text_color(if state == "unsupported" || state == "missing" { th.faint } else { th.text })
        .child(text)
}

pub struct BrowserReceiptViewState {
    pub session_id: Option<String>,
    pub receipt_id: String,
    pub locale: Locale,
    pub loader: ReceiptLoader,
    pub events: Vec<BrowserReceiptViewEvent>,
}

impl BrowserReceiptViewState {
    pub fn new(
        session_id: Option<&str>,
        receipt_id: &str,
        locale: Locale,
        reader: Option<BrowserReceiptReader>,
        supports_observer: bool,
    ) -> Self {
        let mut loader = ReceiptLoader::new(reader, supports_observer);
        loader.watch(
            session_id.map(str::to_string),
            (!receipt_id.is_empty()).then(|| receipt_id.to_string()),
        );
        Self {
            session_id: session_id.map(str::to_string),
            receipt_id: receipt_id.to_string(),
            locale,
            loader,
            events: Vec::new(),
        }
    }

    pub fn sync_props(&mut self, session_id: Option<&str>, receipt_id: &str) {
        self.session_id = session_id.map(str::to_string);
        self.receipt_id = receipt_id.to_string();
        self.loader.watch(
            self.session_id.clone(),
            (!self.receipt_id.is_empty()).then(|| self.receipt_id.clone()),
        );
    }

    pub fn on_mounted(&mut self, element_present: bool) {
        self.loader.on_mounted(element_present);
    }

    pub fn on_intersection(&mut self, intersects: bool) {
        self.loader.on_intersection(intersects);
    }

    pub fn on_before_unmount(&mut self) {
        self.loader.on_before_unmount();
    }

    pub fn state(&self) -> ReceiptLoadState {
        self.loader.state
    }

    pub fn note(&self) -> Option<String> {
        match self.loader.state {
            ReceiptLoadState::Unsupported | ReceiptLoadState::Missing => {
                Some(note_label_for(self.loader.state.as_str(), self.locale))
            }
            _ => None,
        }
    }

    pub fn media(&self) -> Option<(String, String)> {
        self.loader
            .receipt
            .as_ref()
            .map(|receipt| (receipt.url.clone(), "image/jpeg".to_string()))
    }

    pub fn marks(&self) -> Vec<Value> {
        let Some(receipt) = self.loader.receipt.as_ref() else {
            return Vec::new();
        };
        let mut marks = Vec::new();
        let width = receipt.width;
        let height = receipt.height;
        if let Some(box_value) = receipt.r#box.as_ref().and_then(Value::as_object) {
            let get = |key: &str| box_value.get(key).and_then(Value::as_f64).unwrap_or(0.0);
            marks.push(json!({
                "type": "box",
                "tone": "primary",
                "x": get("x") * width,
                "y": get("y") * height,
                "width": get("width") * width,
                "height": get("height") * height,
            }));
        }
        if let Some(point) = receipt.point.as_ref().and_then(Value::as_object) {
            marks.push(json!({
                "type": "point",
                "x": point.get("x").and_then(Value::as_f64).unwrap_or(0.0) * width,
                "y": point.get("y").and_then(Value::as_f64).unwrap_or(0.0) * height,
            }));
        }
        marks
    }

    pub fn open_media(&mut self) -> bool {
        let Some((url, mime_type)) = self.media() else {
            return false;
        };
        self.events
            .push(BrowserReceiptViewEvent::OpenMedia { url, mime_type });
        true
    }

    pub fn scale_marks(&self, marks: &[Value], width: f64, height: f64) -> Vec<Value> {
        marks
            .iter()
            .map(|mark| {
                let mut next = mark.clone();
                if let Some(obj) = next.as_object_mut() {
                    if let Some(x) = obj.get("x").and_then(Value::as_f64) {
                        obj.insert("x".to_string(), json!(x * width));
                    }
                    if let Some(y) = obj.get("y").and_then(Value::as_f64) {
                        obj.insert("y".to_string(), json!(y * height));
                    }
                    if let Some(w) = obj.get("width").and_then(Value::as_f64) {
                        obj.insert("width".to_string(), json!(w * width));
                    }
                    if let Some(h) = obj.get("height").and_then(Value::as_f64) {
                        obj.insert("height".to_string(), json!(h * height));
                    }
                }
                next
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn picks_desktop_only_or_missing_receipt_note_key() {
        assert_eq!(note_key("unsupported"), "tools.browser.detail.receiptDesktopOnly");
        assert_eq!(note_key("missing"), "tools.browser.detail.receiptMissing");
    }
}
