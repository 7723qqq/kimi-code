//! Port of packages/app-components/src/composer/modelMenuShared.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_client::src::lib::model_menu_search::ModelSearchTextRange;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHighlightPart {
    pub text: String,
    pub matched: bool,
}

fn utf16_slice(units: &[u16], start: usize, end: usize) -> String {
    if start >= end || start >= units.len() {
        return String::new();
    }
    let end = end.min(units.len());
    String::from_utf16_lossy(&units[start..end])
}

pub fn highlight_search_text(text: &str, ranges: &[ModelSearchTextRange]) -> Vec<SearchHighlightPart> {
    if ranges.is_empty() {
        return vec![SearchHighlightPart {
            text: text.to_string(),
            matched: false,
        }];
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut parts: Vec<SearchHighlightPart> = Vec::new();
    let mut cursor = 0usize;
    for range in ranges {
        if range.start > cursor {
            let slice = utf16_slice(&units, cursor, range.start);
            if !slice.is_empty() {
                parts.push(SearchHighlightPart {
                    text: slice,
                    matched: false,
                });
            }
        }
        parts.push(SearchHighlightPart {
            text: utf16_slice(&units, range.start, range.end),
            matched: true,
        });
        cursor = range.end;
    }
    if cursor < units.len() {
        parts.push(SearchHighlightPart {
            text: utf16_slice(&units, cursor, units.len()),
            matched: false,
        });
    }
    parts
}


use crate::packages::app_client::src::lib::model_capabilities::ModelCapabilityItem;
use crate::packages::app_core::src::lib::model_thinking::{
    default_thinking_level_for, segments_for, ModelThinkingInfo,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub fn thinking_info_from_value(model: &serde_json::Value) -> ModelThinkingInfo {
    let strings = |key: &str| {
        model
            .get(key)
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let default_effort = model
        .get("defaultEffort")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    let adaptive = model
        .get("adaptiveThinking")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    ModelThinkingInfo {
        capabilities: strings("capabilities"),
        supportEfforts: strings("supportEfforts"),
        defaultEffort: default_effort,
        adaptiveThinking: adaptive,
    }
}

pub fn supports_thinking_submenu(model: &serde_json::Value) -> bool {
    let info = thinking_info_from_value(model);
    crate::packages::app_core::src::lib::model_thinking::model_thinking_availability(Some(&info))
        != "unsupported"
        && !segments_for(Some(&info)).is_empty()
}

pub fn default_effort_for_value(model: &serde_json::Value) -> String {
    let info = thinking_info_from_value(model);
    default_thinking_level_for(Some(&info))
}

pub fn segments_for_value(model: &serde_json::Value) -> Vec<String> {
    let info = thinking_info_from_value(model);
    segments_for(Some(&info))
}

pub fn model_thinking_availability_value(model: &serde_json::Value) -> &'static str {
    let info = thinking_info_from_value(model);
    crate::packages::app_core::src::lib::model_thinking::model_thinking_availability(Some(&info))
}

pub fn model_capability_text(item: &ModelCapabilityItem, locale: Locale) -> String {
    match item {
        ModelCapabilityItem::Context { size } => t(locale, "model.capabilityContext").replace("{size}", size),
        ModelCapabilityItem::Image => t(locale, "model.capabilityImageInput").to_string(),
        ModelCapabilityItem::Tool => t(locale, "model.capabilityToolUse").to_string(),
        ModelCapabilityItem::Thinking => t(locale, "model.capabilityThinking").to_string(),
        ModelCapabilityItem::AlwaysThinking => t(locale, "model.capabilityAlwaysThinking").to_string(),
    }
}

pub fn track_row_element<T>(row_elements: &mut std::collections::HashMap<String, T>, key: &str, el: Option<T>) {
    match el {
        Some(node) => {
            row_elements.insert(key.to_string(), node);
        }
        None => {
            row_elements.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::lib::model_menu_search::ModelSearchTextRange;

    #[core::prelude::v1::test]
    fn returns_single_unmatched_part_without_ranges() {
        assert_eq!(
            highlight_search_text("Kimi Pro", &[]),
            vec![SearchHighlightPart {
                text: "Kimi Pro".to_string(),
                matched: false,
            }]
        );
    }

    #[core::prelude::v1::test]
    fn splits_text_around_ranges() {
        let ranges = vec![
            ModelSearchTextRange { start: 0, end: 4 },
            ModelSearchTextRange { start: 5, end: 8 },
        ];
        assert_eq!(
            highlight_search_text("Kimi Pro Max", &ranges),
            vec![
                SearchHighlightPart { text: "Kimi".into(), matched: true },
                SearchHighlightPart { text: " ".into(), matched: false },
                SearchHighlightPart { text: "Pro".into(), matched: true },
                SearchHighlightPart { text: " Max".into(), matched: false },
            ]
        );
    }

    #[core::prelude::v1::test]
    fn slices_ranges_by_utf16_code_units() {
        let ranges = vec![ModelSearchTextRange { start: 2, end: 6 }];
        assert_eq!(
            highlight_search_text("😀Kimi", &ranges),
            vec![
                SearchHighlightPart { text: "😀".into(), matched: false },
                SearchHighlightPart { text: "Kimi".into(), matched: true },
            ]
        );
    }
}