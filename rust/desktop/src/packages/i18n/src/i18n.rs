//! Port of `packages/i18n/src/i18n.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::packages::i18n_shared::src::core::interpolate;
use crate::packages::i18n_shared::src::detect::detect_locale_node;
use crate::packages::i18n_shared::src::types::Locale;
use crate::packages::i18n::src::locales::{en, zh};

pub const TS_SOURCE: &str = "packages/i18n/src/i18n.ts";
pub const TS_LINES: usize = 86;

pub type TranslationKey = String;
pub type Engine = &'static str;
pub type Params = HashMap<String, String>;

fn en_map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(en::locale_map)
}

fn zh_map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(zh::locale_map)
}

fn locale_slot() -> &'static Mutex<Locale> {
    static LOCALE: OnceLock<Mutex<Locale>> = OnceLock::new();
    LOCALE.get_or_init(|| Mutex::new(detect_locale_node()))
}

fn normalize_locale(locale: &str) -> Locale {
    if locale == "en" || locale == "zh" { locale.to_string() } else { "en".to_string() }
}

pub fn set_locale(locale: &str) {
    if locale == "en" || locale == "zh" {
        if let Ok(mut current) = locale_slot().lock() {
            *current = locale.to_string();
        }
    }
}

pub fn get_locale() -> Locale {
    locale_slot().lock().map(|value| value.clone()).unwrap_or_else(|_| "en".to_string())
}

pub fn get_engine() -> Engine { "js" }

pub fn translate_pure(key: &str, params: Option<&Params>) -> String {
    let locale = get_locale();
    let map = if locale == "zh" { zh_map() } else { en_map() };
    let message = map.get(key).or_else(|| en_map().get(key));
    match message {
        None => key.to_string(),
        Some(text) => match params {
            Some(values) => interpolate(text, values),
            None => text.clone(),
        },
    }
}

pub fn t(key: &str, params: Option<&Params>) -> String {
    translate_pure(key, params)
}

pub fn t_with(key: &str, pairs: &[(&str, &str)]) -> String {
    let params: Params = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    translate_pure(key, Some(&params))
}

pub fn normalize_locale_for_test(locale: &str) -> Locale { normalize_locale(locale) }

fn flatten_messages(obj: &serde_json::Map<String, serde_json::Value>, prefix: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for (key, value) in obj {
        let full_key = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
        match value {
            serde_json::Value::String(s) => {
                map.insert(full_key, s.clone());
            }
            serde_json::Value::Object(nested) => {
                map.extend(flatten_messages(nested, &full_key));
            }
            _ => {}
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn locales_have_entries_and_translate_with_fallback_and_interpolation() {
        assert_eq!(en::locale_map().len(), 686);
        assert_eq!(zh::locale_map().len(), 686);
        assert_eq!(get_engine(), "js");
        set_locale("zh");
        assert_eq!(get_locale(), "zh");
        assert_eq!(t("errors.configInvalid", None), "配置无效");
        set_locale("fr");
        assert_eq!(get_locale(), "zh");
        set_locale("en");
        assert_eq!(t("missing.key", None), "missing.key");
        let mut params = Params::new();
        params.insert("name".into(), "Kim".into());
        let key = en::locale_map().iter().find(|(_, v)| v.contains("{{")).map(|(k, _)| k.clone());
        if let Some(key) = key {
            let rendered = t(&key, Some(&params));
            assert_ne!(rendered, key);
        }
        assert_eq!(t_with("errors.configInvalid", &[("x", "y")]), "Invalid configuration");
    }
}