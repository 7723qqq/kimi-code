//! Port of `packages/i18n-shared/src/types.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/i18n-shared/src/types.ts";
pub const TS_LINES: usize = 108;

pub type Locale = String;
pub const LOCALE_VALUES: &[&str] = &["en", "zh"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleMeta {
    pub code: Locale,
    pub label: String,
    pub short: String,
}

pub fn locales() -> Vec<LocaleMeta> {
    vec![
        LocaleMeta { code: "en".to_string(), label: "English".to_string(), short: "EN".to_string() },
        LocaleMeta { code: "zh".to_string(), label: "中文".to_string(), short: "中".to_string() },
    ]
}

pub const DEFAULT_LOCALE: &str = "en";

pub fn locale_meta(locale: &str) -> LocaleMeta {
    let all = locales();
    all.iter().find(|entry| entry.code == locale).cloned().unwrap_or_else(|| all[0].clone())
}

pub fn other_locale(locale: &str) -> Locale {
    if locale == "en" { "zh".to_string() } else { "en".to_string() }
}

pub type MessageValue = serde_json::Value;

pub fn collect_leaf_keys(obj: &MessageValue, prefix: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(map) = obj.as_object() {
        for (key, value) in map {
            let full_key = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
            if value.is_object() {
                keys.extend(collect_leaf_keys(value, &full_key));
            } else {
                keys.push(full_key);
            }
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn meta_and_locales() {
        assert_eq!(locale_meta("en").label, "English");
        assert_eq!(locale_meta("zh").short, "中");
        assert_eq!(locale_meta("fr").code, "en");
        assert_eq!(other_locale("en"), "zh");
        assert_eq!(other_locale("zh"), "en");
    }

    #[core::prelude::v1::test]
    fn leaf_keys() {
        let tree = json!({"common": {"ok": "OK", "cancel": "Cancel"}, "title": "T"});
        let mut keys = collect_leaf_keys(&tree, "");
        keys.sort();
        assert_eq!(keys, vec!["common.cancel", "common.ok", "title"]);
    }
}