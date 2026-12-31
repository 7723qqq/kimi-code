//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserReceiptStrip.vue` (79 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserReceiptStrip.vue";
pub const TS_LINES: usize = 79;

pub const TS_FUNCTIONS: &[&str] = &["shouldShowStrip", "frameCaption"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MIN_FRAMES_TO_SHOW: usize = 2;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
}

pub fn should_show_strip(frame_count: usize) -> bool {
    frame_count >= MIN_FRAMES_TO_SHOW
}

pub fn frame_caption(label: &str, detail: Option<&str>) -> String {
    match detail.filter(|d| !d.is_empty()) {
        Some(d) => format!("{label} {d}"),
        None => label.to_string(),
    }
}

pub fn browser_receipt_strip_el(frames: &[ReceiptFrame], th: Theme) -> Div {
    if !should_show_strip(frames.len()) {
        return div();
    }
    let mut strip = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .py(px(4.));
    for frame in frames {
        strip = strip.child(
            div()
                .rounded(px(6.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.sunken)
                .px(px(8.))
                .py(px(4.))
                .text_size(px(11.))
                .text_color(th.muted)
                .child(frame.caption.clone()),
        );
    }
    strip
}


use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_tool_presentation, browser_tool_receipt, browser_tool_source_from_tool_call,
    is_browser_tool, BrowserToolContext,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq)]
pub struct ReceiptStripItem {
    pub kind: String,
    pub tool: ToolCall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptFrame {
    pub key: String,
    pub session_id: String,
    pub receipt_id: String,
    pub caption: String,
}

pub trait BrowserReceiptStripHost {
    fn has_reader(&self) -> bool;
    fn context_for(&self, tool_id: &str) -> Option<BrowserToolContext>;
}

#[derive(Default)]
pub struct DesktopBrowserReceiptStripHost;

impl BrowserReceiptStripHost for DesktopBrowserReceiptStripHost {
    fn has_reader(&self) -> bool { false }
    fn context_for(&self, _tool_id: &str) -> Option<BrowserToolContext> { None }
}

fn translate(locale: Locale, key: &str, params: Option<&Value>) -> String {
    let mut text = t(locale, key).to_string();
    if let Some(Value::Object(map)) = params {
        for (name, value) in map {
            let value = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
            text = text.replace(&format!("{{{name}}}"), &value);
        }
    }
    text
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReceiptStripState {
    pub items: Vec<ReceiptStripItem>,
    pub locale: Locale,
}

impl BrowserReceiptStripState {
    pub fn new(items: Vec<ReceiptStripItem>, locale: Locale) -> Self {
        Self { items, locale }
    }

    pub fn sync_items(&mut self, items: Vec<ReceiptStripItem>) {
        self.items = items;
    }

    pub fn frames(&self, host: &dyn BrowserReceiptStripHost) -> Vec<ReceiptFrame> {
        if !host.has_reader() {
            return Vec::new();
        }
        let mut list = Vec::new();
        for item in &self.items {
            if item.kind != "tool" || !is_browser_tool(&item.tool.name) {
                continue;
            }
            let tool_source = browser_tool_source_from_tool_call(&item.tool);
            let Some(receipt_id) = browser_tool_receipt(&tool_source) else {
                continue;
            };
            let Some(context) = host.context_for(&item.tool.id) else {
                continue;
            };
            let Some(session_id) = context.session_id.clone().filter(|value| !value.is_empty()) else {
                continue;
            };
            let translator = |key: &str, params: Option<&Value>| translate(self.locale, key, params);
            let presentation = browser_tool_presentation(&tool_source, &context, &translator, None);
            let caption = if presentation.detail.is_empty() {
                presentation.label
            } else {
                format!("{} {}", presentation.label, presentation.detail)
            };
            list.push(ReceiptFrame {
                key: item.tool.id.clone(),
                session_id,
                receipt_id,
                caption,
            });
        }
        list
    }

    pub fn visible(&self, host: &dyn BrowserReceiptStripHost) -> bool {
        should_show_strip(self.frames(host).len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hides_strip_with_fewer_than_two_frames() {
        assert!(!should_show_strip(0));
        assert!(!should_show_strip(1));
        assert!(should_show_strip(2));
        assert_eq!(frame_caption("Click", Some("Submit")), "Click Submit");
        assert_eq!(frame_caption("Click", None), "Click");
    }
}
