//! Port of `apps/desktop/src/main/browser/browser-user-agent.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::browser_user_agent::{
    browser_user_agent_override, default_browser_user_agent_override, BrowserHostArchitecture,
    BrowserUserAgentOverride,
};
use serde_json::Value;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-user-agent.ts";
pub const TS_LINES: usize = 39;

type PreferencesProvider = Box<dyn Fn() -> Value + Send + Sync>;

fn preferences_provider() -> &'static Mutex<Option<PreferencesProvider>> {
    static PROVIDER: OnceLock<Mutex<Option<PreferencesProvider>>> = OnceLock::new();
    PROVIDER.get_or_init(|| Mutex::new(None))
}

pub fn set_browser_preferences_provider(provider: impl Fn() -> Value + Send + Sync + 'static) {
    *preferences_provider().lock().unwrap() = Some(Box::new(provider));
    reset_custom_browser_user_agent_cache();
}

#[derive(Clone, Debug)]
enum CacheSlot {
    Uncached,
    Cached(Option<BrowserUserAgentOverride>),
}

fn cache_slot() -> &'static Mutex<CacheSlot> {
    static CACHE: OnceLock<Mutex<CacheSlot>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(CacheSlot::Uncached))
}

pub fn browser_host_architecture(arch: &str) -> BrowserHostArchitecture {
    if arch == "arm64" || arch == "arm" { "arm" } else { "x86" }
}

pub fn electron_user_agent(fallback: &str) -> String {
    fallback.to_string()
}

pub fn default_browser_user_agent(electron_ua: &str) -> String {
    stripped_browser_user_agent(electron_ua)
}

fn stripped_browser_user_agent(value: &str) -> String {
    default_browser_user_agent_override(value, "x86").user_agent
}

pub fn custom_browser_user_agent_with(preferences: &Value, architecture: BrowserHostArchitecture) -> Option<BrowserUserAgentOverride> {
    let value = preferences.get("customUserAgent")?;
    if value.is_null() {
        return None;
    }
    let text = value.as_str()?;
    Some(browser_user_agent_override(text, architecture))
}

pub fn custom_browser_user_agent(architecture: BrowserHostArchitecture) -> Option<BrowserUserAgentOverride> {
    let mut slot = cache_slot().lock().unwrap();
    if let CacheSlot::Cached(value) = &*slot {
        return value.clone();
    }
    let prefs = preferences_provider()
        .lock()
        .unwrap()
        .as_ref()
        .map(|provider| provider())
        .unwrap_or(Value::Null);
    let override_value = custom_browser_user_agent_with(&prefs, architecture);
    *slot = CacheSlot::Cached(override_value.clone());
    override_value
}

pub fn active_browser_user_agent(electron_ua: &str, architecture: BrowserHostArchitecture) -> BrowserUserAgentOverride {
    custom_browser_user_agent(architecture)
        .unwrap_or_else(|| default_browser_user_agent_override(electron_ua, architecture))
}

pub fn reset_custom_browser_user_agent_cache() {
    *cache_slot().lock().unwrap() = CacheSlot::Uncached;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn caches_custom_agent_and_falls_back_to_default() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(0usize));
        let c = calls.clone();
        set_browser_preferences_provider(move || {
            *c.lock().unwrap() += 1;
            json!({"customUserAgent": null})
        });
        assert_eq!(browser_host_architecture("arm64"), "arm");
        assert_eq!(browser_host_architecture("x64"), "x86");
        assert!(custom_browser_user_agent("x86").is_none());
        assert!(custom_browser_user_agent("x86").is_none());
        assert_eq!(*calls.lock().unwrap(), 1);
        set_browser_preferences_provider(|| json!({"customUserAgent": "Zed/1.0"}));
        let custom = custom_browser_user_agent("arm").unwrap();
        assert_eq!(custom.user_agent, "Zed/1.0");
        assert_eq!(active_browser_user_agent("Mozilla/5.0 Chrome/120.0.0.0", "x86").user_agent, "Zed/1.0");
        set_browser_preferences_provider(|| json!({"customUserAgent": null}));
        assert!(active_browser_user_agent("Mozilla/5.0 Chrome/120.0.1.2 Safari/537.36", "x86").user_agent.contains("120.0.0.0"));
        reset_custom_browser_user_agent_cache();
    }
}