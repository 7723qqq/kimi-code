//! Port of `apps/desktop/src/renderer/components/UpdateIndicator.vue` (179 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/UpdateIndicator.vue";
pub const TS_LINES: usize = 179;

pub const TS_FUNCTIONS: &[&str] = &["pillText", "shortPillText", "iconName", "trackChannel"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

pub fn track_channel(configured_channel: Option<&str>, current_version: &str) -> String {
    if let Some(ch) = configured_channel.filter(|c| !c.is_empty()) {
        return ch.to_string();
    }
    if current_version.contains("-canary.") {
        "canary".to_string()
    } else {
        "latest".to_string()
    }
}

pub fn pill_text(state: &str, percent: Option<u64>, locale: Locale) -> String {
    match state {
        "available" => t(locale, "sidebar.update").to_string(),
        "downloading" => format!("{}%", percent.unwrap_or(0)),
        "downloaded" => t(locale, "sidebar.updateDone").to_string(),
        "error" => t(locale, "sidebar.updateFailed").to_string(),
        _ => String::new(),
    }
}

pub fn short_pill_text(state: &str, percent: Option<u64>, locale: Locale) -> String {
    if state == "downloaded" {
        t(locale, "sidebar.updateRestartShort").to_string()
    } else {
        pill_text(state, percent, locale)
    }
}

pub fn icon_name(state: &str) -> &'static str {
    if state == "error" { "alert-triangle" } else { "download" }
}

#[derive(Clone, Debug, Default)]
pub struct UpdateShownTracker {
    seen: HashSet<String>,
}

impl UpdateShownTracker {
    pub fn version_props(version: Option<&str>, channel: &str) -> Value {
        let mut props = serde_json::Map::new();
        if let Some(v) = version {
            props.insert("version".into(), json!(v));
        }
        props.insert("channel".into(), json!(channel));
        Value::Object(props)
    }

    pub fn track_shown(&mut self, visible: bool, version: Option<&str>, state: &str, channel: &str) -> Option<Value> {
        self.record_shown(visible, version, state, channel)
    }

    pub fn record_shown(&mut self, visible: bool, version: Option<&str>, state: &str, channel: &str) -> Option<Value> {
        if !visible {
            return None;
        }
        let key = version.unwrap_or(state).to_string();
        if !self.seen.insert(key) {
            return None;
        }
        let mut props = serde_json::Map::new();
        if let Some(v) = version {
            props.insert("version".into(), json!(v));
        }
        props.insert("channel".into(), json!(channel));
        Some(Value::Object(props))
    }
}

pub fn update_indicator_el(state: &str, percent: Option<u64>, compact: bool, locale: Locale) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let text = if compact {
        short_pill_text(state, percent, locale)
    } else {
        pill_text(state, percent, locale)
    };
    if text.is_empty() {
        return div().into_any_element();
    }
    let is_error = state == "error";
    let icon_svg = if is_error {
        "kimi/warning.svg"
    } else {
        "kimi/download.svg"
    };
    let icon_color = if is_error { th.danger } else { th.accent };
    div()
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(999.0))
        .border_1()
        .border_color(if is_error { th.danger_bd } else { th.accent })
        .bg(if is_error { th.danger_soft } else { th.accent_soft })
        .text_xs()
        .text_color(icon_color)
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(gpui::svg().path(icon_svg).size(px(12.0)).text_color(icon_color))
        .child(text)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_labels_icons_channel_and_dedupes_telemetry() {
        assert_eq!(track_channel(None, "2.11.0-canary.1"), "canary");
        assert_eq!(track_channel(None, "2.11.0"), "latest");
        assert_eq!(track_channel(Some("preview"), "2.11.0"), "preview");
        assert_eq!(pill_text("downloading", Some(42), Locale::En), "42%");
        assert_eq!(pill_text("downloading", None, Locale::En), "0%");
        assert_eq!(icon_name("error"), "alert-triangle");
        assert_eq!(icon_name("available"), "download");

        let mut tracker = UpdateShownTracker::default();
        assert!(tracker.record_shown(false, Some("1.0"), "available", "latest").is_none());
        let first = tracker.record_shown(true, Some("1.0"), "available", "latest").unwrap();
        assert_eq!(first["version"], "1.0");
        assert_eq!(first["channel"], "latest");
        assert!(tracker.record_shown(true, Some("1.0"), "available", "latest").is_none());
    }
}
