//! Port of `packages/i18n-shared/src/detect.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use super::types::Locale;
use std::sync::{Arc, Mutex, OnceLock};

pub trait WebStorage: Send + Sync {
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&self, key: &str, value: &str);
    fn remove_item(&self, key: &str);
}

fn storage_cell() -> &'static Mutex<Option<Arc<dyn WebStorage>>> {
    static CELL: OnceLock<Mutex<Option<Arc<dyn WebStorage>>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

fn navigator_language_cell() -> &'static Mutex<Option<String>> {
    static CELL: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn set_web_storage(storage: Option<Arc<dyn WebStorage>>) {
    *storage_cell().lock().unwrap() = storage;
}

pub fn set_navigator_language(language: Option<String>) {
    *navigator_language_cell().lock().unwrap() = language;
}

pub fn web_storage_get_item(key: &str) -> Option<String> {
    let storage = storage_cell().lock().unwrap().clone();
    storage.and_then(|storage| storage.get_item(key))
}

pub fn web_storage_set_item(key: &str, value: &str) {
    let storage = storage_cell().lock().unwrap().clone();
    if let Some(storage) = storage {
        storage.set_item(key, value);
    }
}

pub fn web_storage_remove_item(key: &str) {
    let storage = storage_cell().lock().unwrap().clone();
    if let Some(storage) = storage {
        storage.remove_item(key);
    }
}

fn navigator_language() -> Option<String> {
    navigator_language_cell().lock().unwrap().clone()
}

pub const TS_SOURCE: &str = "packages/i18n-shared/src/detect.ts";
pub const TS_LINES: usize = 103;

fn language_subtag(lang: &str) -> String {
    let normalized = lang.trim().to_lowercase();
    normalized.chars().take_while(|c| c.is_ascii_alphabetic()).collect()
}

fn is_zh(lang: Option<&str>) -> bool {
    lang.map(|l| !l.is_empty() && language_subtag(l) == "zh").unwrap_or(false)
}

fn is_en(lang: Option<&str>) -> bool {
    lang.map(|l| !l.is_empty() && language_subtag(l) == "en").unwrap_or(false)
}

pub fn detect_locale_node_with(
    kimi_lang: Option<&str>,
    lang: Option<&str>,
    lc_all: Option<&str>,
    lc_messages: Option<&str>,
) -> Locale {
    if kimi_lang == Some("zh") || is_zh(kimi_lang) {
        return "zh".to_string();
    }
    if kimi_lang == Some("en") || is_en(kimi_lang) {
        return "en".to_string();
    }
    let system_lang = lang.or(lc_all).or(lc_messages);
    if is_zh(system_lang) {
        return "zh".to_string();
    }
    "en".to_string()
}

pub fn detect_locale_node() -> Locale {
    let kimi = std::env::var("KIMI_LANG").ok();
    let lang = std::env::var("LANG").ok();
    let lc_all = std::env::var("LC_ALL").ok();
    let lc_messages = std::env::var("LC_MESSAGES").ok();
    detect_locale_node_with(kimi.as_deref(), lang.as_deref(), lc_all.as_deref(), lc_messages.as_deref())
}

pub fn detect_locale_web_with(stored: Option<&str>, navigator_language: Option<&str>) -> Locale {
    if let Some(value) = stored {
        if value == "en" || value == "zh" {
            return value.to_string();
        }
    }
    if is_zh(navigator_language) {
        return "zh".to_string();
    }
    "en".to_string()
}

pub fn detect_locale_web(storage_key: Option<&str>) -> Locale {
    if let Some(key) = storage_key {
        if !key.is_empty() {
            if let Some(stored) = web_storage_get_item(key) {
                if stored == "en" || stored == "zh" {
                    return stored;
                }
            }
        }
    }
    if let Some(language) = navigator_language() {
        if !language.is_empty() && is_zh(Some(&language)) {
            return "zh".to_string();
        }
    }
    "en".to_string()
}

pub fn detect_locale(storage_key: Option<&str>) -> Locale {
    if std::env::var_os("KIMI_LANG").is_some() || std::env::var_os("LANG").is_some() {
        detect_locale_node()
    } else {
        detect_locale_web(storage_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn node_priority() {
        assert_eq!(detect_locale_node_with(Some("zh-CN"), None, None, None), "zh");
        assert_eq!(detect_locale_node_with(Some("en-US"), Some("zh_CN"), None, None), "en");
        assert_eq!(detect_locale_node_with(None, Some("zh_TW"), None, None), "zh");
        assert_eq!(detect_locale_node_with(None, None, Some("en_GB"), Some("zh_CN")), "en");
        assert_eq!(detect_locale_node_with(Some("zho"), Some("zhx"), None, None), "en");
        assert_eq!(detect_locale_node_with(Some("enm"), None, None, None), "en");
    }

    #[core::prelude::v1::test]
    fn web_prefers_stored() {
        assert_eq!(detect_locale_web_with(Some("zh"), Some("en-US")), "zh");
        assert_eq!(detect_locale_web_with(Some("fr"), Some("zh-Hant")), "zh");
        assert_eq!(detect_locale_web_with(None, Some("en-US")), "en");
    }
}