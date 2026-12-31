//! Port of `apps/desktop/src/renderer/uiPreferencesBoot.ts`.
#![allow(dead_code, unused_imports)]

use std::sync::OnceLock;

use serde_json::Value;

use crate::apps::desktop::src::renderer::public::boot::{
    compute_boot_preferences, BootPreferences,
};
use crate::packages::app_ui::src::theme::set_active_theme_scheme;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/uiPreferencesBoot.ts";
pub const TS_LINES: usize = 4;

static BOOT_PREFS: OnceLock<BootPreferences> = OnceLock::new();

pub fn boot_ui_preferences(server_key: &str, bind: &mut dyn FnMut(&str)) {
    bind(server_key);
}

pub fn apply_boot_preferences(prefs_json: &Value) -> BootPreferences {
    let color_scheme = prefs_json
        .get("color_scheme")
        .or_else(|| prefs_json.get("colorScheme"))
        .or_else(|| prefs_json.get("kimi-web.color-scheme"))
        .and_then(Value::as_str);
    let font_scale = prefs_json
        .get("font_scale")
        .or_else(|| prefs_json.get("fontScale"))
        .or_else(|| prefs_json.get("kimi-web.font-scale"))
        .and_then(Value::as_str);
    let legacy_px = prefs_json
        .get("ui_font_size")
        .or_else(|| prefs_json.get("kimi-web.ui-font-size"))
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_f64().map(|n| n.to_string()))
        });
    let fonts_raw = prefs_json
        .get("fonts")
        .or_else(|| prefs_json.get("kimi-web.fonts"))
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.is_object().then(|| v.to_string()))
        });
    let resolved = compute_boot_preferences(
        color_scheme,
        font_scale,
        legacy_px.as_deref(),
        fonts_raw.as_deref(),
    );
    if std::env::var("KIMI_DESKTOP_THEME").is_err() {
        if let Some(scheme) = resolved.color_scheme.as_deref() {
            set_active_theme_scheme(scheme);
        }
    }
    let _ = BOOT_PREFS.set(resolved.clone());
    resolved
}

pub fn cached_boot_preferences() -> Option<&'static BootPreferences> {
    BOOT_PREFS.get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn resolves_and_applies_boot_preferences_from_local_json() {
        let resolved = apply_boot_preferences(&json!({
            "color_scheme": "dark",
            "font_scale": "xxlarge",
            "fonts": {
                "code": { "mode": "kimi" },
                "terminal": { "follow": true, "size": 15 }
            }
        }));
        assert_eq!(resolved.color_scheme.as_deref(), Some("dark"));
        assert_eq!(resolved.font_scale, "xlarge");
        assert_eq!(
            resolved.css_vars.get("--user-font-mono").map(String::as_str),
            Some("\"JetBrains Mono Variable\"")
        );
        assert_eq!(
            resolved.css_vars.get("--user-terminal-size").map(String::as_str),
            Some("15px")
        );
        set_active_theme_scheme("system");
    }
}