//! Port of `packages/product/src/resource-configs/node/select.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::path::Path;

use serde_json::Value;

use super::super::common::audience::ResourceConfigAudience;
use super::super::common::definition::{ResourceConfigDefinition, ResourceConfigItem};
use super::super::common::rules::{
    format_iso_utc_ms, meets_resource_config_rules, should_display_resource_config_item,
    ResourceConfigContext, ResourceConfigShownRecord,
};
use super::audience::audience_from_user_info;
use super::shown_state::{
    read_resource_config_shown_state, resource_config_shown_state_file,
    write_resource_config_shown_state,
};

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/node/select.ts";
pub const TS_LINES: usize = 78;

pub fn current_resource_config_system_for(platform: &str) -> String {
    match platform {
        "darwin" => "mac".to_string(),
        "win32" => "win".to_string(),
        other => other.to_string(),
    }
}

pub fn current_resource_config_system() -> String {
    let platform = if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else {
        "linux"
    };
    current_resource_config_system_for(platform)
}

fn default_random() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    f64::from(nanos) / 1_000_000_000.0
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

#[allow(clippy::too_many_arguments)]
pub fn select_resource_config_item<T: Clone>(
    definition: &ResourceConfigDefinition<T>,
    client_version: &str,
    cache_dir: &Path,
    fetch_config: &mut dyn FnMut(&str) -> Result<Value, String>,
    get_user_info: &mut dyn FnMut() -> Result<Option<Value>, String>,
    now: f64,
    random: Option<f64>,
    system: Option<&str>,
) -> Option<ResourceConfigItem<T>> {
    let config = match fetch_config(definition.name) {
        Ok(value) if !value.is_null() => value,
        _ => return None,
    };
    let audience = match get_user_info() {
        Ok(result) => audience_from_user_info(result.as_ref()),
        Err(_) => ResourceConfigAudience::unknown(),
    };
    let file = resource_config_shown_state_file(definition.name, definition.client, cache_dir);
    let shown = read_resource_config_shown_state(&file);
    let system = match system {
        Some(system) => system.to_string(),
        None => current_resource_config_system(),
    };
    let context = ResourceConfigContext {
        client_version: client_version.to_string(),
        system,
        audience,
        now,
    };
    let mut candidates: Vec<ResourceConfigItem<T>> = Vec::new();
    for raw in definition.items(&config) {
        let Some(item) = definition.parse(&raw) else { continue };
        if !meets_resource_config_rules(&item.rules, &context) {
            continue;
        }
        if !should_display_resource_config_item(&item.id, &item.rules, &shown, now) {
            continue;
        }
        candidates.push(item);
    }
    if candidates.is_empty() {
        return None;
    }
    if definition.select == "first" {
        return candidates.into_iter().next();
    }
    let random = random.unwrap_or_else(default_random);
    let index = ((random * candidates.len() as f64).floor() as usize).min(candidates.len() - 1);
    candidates.into_iter().nth(index)
}

pub fn mark_resource_config_item_shown(
    definition_name: &str,
    client: &str,
    id: &str,
    cache_dir: &Path,
    now: f64,
) -> Result<(), String> {
    let file = resource_config_shown_state_file(definition_name, client, cache_dir);
    let mut state = read_resource_config_shown_state(&file);
    state
        .shown
        .insert(id.to_string(), ResourceConfigShownRecord { last_shown_at: format_iso_utc_ms(now) });
    write_resource_config_shown_state(&file, &state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::product::src::resource_configs::common::desktop_announcement::desktop_announcement_definition;
    use serde_json::json;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let suffix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("kimi-rc-select-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn iso(value: &str) -> f64 {
        crate::packages::product::src::resource_configs::common::rules::parse_iso_time_ms(value).unwrap()
    }

    fn popup(overrides: Value) -> Value {
        let mut base = json!({
            "popup_id": "desktop_popup_1",
            "size": "large",
            "media": { "type": "video", "url": "https://cdn.example.com/popup.mp4" },
            "title": { "zh": "新版本上线", "en": "Desktop Release" },
            "maintext": { "zh": "桌面端新能力", "en": "New desktop features" },
            "buttons": [
                { "role": "primary", "action": "link", "text": { "zh": "立即了解", "en": "Learn More" }, "link": "https://example.com/code" },
                { "role": "plain", "action": "close", "text": { "zh": "稍后再说", "en": "Later" } }
            ],
            "display": "cooldown",
            "display_ttl_hours": 24,
            "min_version": "1.0.0",
            "systems": ["mac", "win"],
            "kfc_audience": { "login": "all", "region": "all" }
        });
        if let (Some(base_obj), Some(over_obj)) = (base.as_object_mut(), overrides.as_object()) {
            for (k, v) in over_obj {
                if v.is_null() {
                    base_obj.remove(k);
                } else {
                    base_obj.insert(k.clone(), v.clone());
                }
            }
        }
        base
    }

    fn system_name() -> String {
        current_resource_config_system_for("darwin")
    }

    #[core::prelude::v1::test]
    fn system_names_and_time_helpers() {
        assert_eq!(current_resource_config_system_for("darwin"), "mac");
        assert_eq!(current_resource_config_system_for("win32"), "win");
        assert_eq!(current_resource_config_system_for("linux"), "linux");
        assert!(!current_resource_config_system_for("darwin").is_empty());
    }

    #[core::prelude::v1::test]
    fn selects_first_displayable_desktop_announcement() {
        let dir = temp_dir("announcement");
        let def = desktop_announcement_definition();
        let now = iso("2026-12-18T12:00:00.000Z");
        let mut fetch = |_name: &str| Ok(json!({ "popups": [popup(json!({}))] }));
        let mut user = || Ok(None);
        let item = select_resource_config_item(&def, "1.7.1", &dir, &mut fetch, &mut user, now, None, Some(&system_name())).unwrap();
        assert_eq!(item.id, "desktop_popup_1");
        assert_eq!(item.content.popup_id, "desktop_popup_1");

        let mut fetch_skips = |_name: &str| Ok(json!({ "popups": [
            popup(json!({ "popup_id": "linux_only", "systems": ["linux"] })),
            popup(json!({ "popup_id": "second" })),
            popup(json!({ "popup_id": "third" }))
        ] }));
        let mut user = || Ok(None);
        let picked = select_resource_config_item(&def, "1.7.1", &dir, &mut fetch_skips, &mut user, now, None, Some(&system_name())).unwrap();
        assert_eq!(picked.id, "second");

        let mut fetch_bad = |_name: &str| Ok(json!({ "popups": [
            popup(json!({ "media": null })),
            popup(json!({ "popup_id": "complete" }))
        ] }));
        let mut user = || Ok(None);
        let picked = select_resource_config_item(&def, "1.7.1", &dir, &mut fetch_bad, &mut user, now, None, Some(&system_name())).unwrap();
        assert_eq!(picked.id, "complete");

        let mut fetch_old = |_name: &str| Ok(json!({ "popups": [popup(json!({ "min_version": "2.0.0" }))] }));
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "1.7.1", &dir, &mut fetch_old, &mut user, now, None, Some(&system_name())).is_none());
        let mut fetch_max = |_name: &str| Ok(json!({ "popups": [popup(json!({ "max_version": "1.7.1" }))] }));
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "1.7.1", &dir, &mut fetch_max, &mut user, now, None, Some(&system_name())).is_none());
        let mut fetch_linux = |_name: &str| Ok(json!({ "popups": [popup(json!({ "systems": ["mac", "win"] }))] }));
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "1.7.1", &dir, &mut fetch_linux, &mut user, now, None, Some("linux")).is_none());
        let mut fetch_login = |_name: &str| Ok(json!({ "popups": [popup(json!({ "kfc_audience": { "login": "logged_in", "tiers": [20, 25] } }))] }));
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "1.7.1", &dir, &mut fetch_login, &mut user, now, None, Some(&system_name())).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn once_items_are_hidden_after_mark_shown() {
        let dir = temp_dir("once");
        let def = desktop_announcement_definition();
        let now = iso("2026-12-18T12:00:00.000Z");
        let mut fetch = |_name: &str| Ok(json!({ "popups": [popup(json!({ "display": "once" }))] }));
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "1.7.1", &dir, &mut fetch, &mut user, now, None, Some(&system_name())).is_some());
        mark_resource_config_item_shown(def.name, def.client, "desktop_popup_1", &dir, now).unwrap();
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "1.7.1", &dir, &mut fetch, &mut user, now, None, Some(&system_name())).is_none());
        let state = read_resource_config_shown_state(&resource_config_shown_state_file(def.name, def.client, &dir));
        assert_eq!(state.shown["desktop_popup_1"].last_shown_at, "2026-12-18T12:00:00.000Z");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn selects_client_banner_by_platform_system_time_and_random() {
        use crate::packages::product::src::resource_configs::node::client_banner::client_banner_definition;
        let dir = temp_dir("banner");
        let def = client_banner_definition();
        let now = iso("2026-06-15T04:00:00.000Z");
        let mut fetch = |_name: &str| Ok(json!({ "banner_tips": [
            { "banner_id": "a", "banner_enabled": true, "banner_maintext": "First" },
            { "banner_id": "b", "banner_enabled": true, "banner_maintext": "Second" },
            { "banner_id": "c", "banner_enabled": true, "banner_maintext": "Third" }
        ] }));
        let mut user = || Ok(Some(json!({ "kind": "ok", "userInfo": { "userLevel": 27, "goodsVersion": 1, "region": "REGION_CN" } })));
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch, &mut user, now, Some(0.0), Some("mac")).unwrap().content.main_text.as_deref(), Some("First"));
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch, &mut user, now, Some(0.5), Some("mac")).unwrap().content.main_text.as_deref(), Some("Second"));
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch, &mut user, now, Some(0.99), Some("mac")).unwrap().content.main_text.as_deref(), Some("Third"));
        let mut fetch_filter = |_name: &str| Ok(json!({ "banner_tips": [
            { "banner_id": "too-new", "banner_enabled": true, "banner_maintext": "Too new", "banner_min_version": "0.15.0" },
            { "banner_id": "too-old", "banner_enabled": true, "banner_maintext": "Too old", "banner_max_version": "0.14.0" },
            { "banner_id": "pinned", "banner_enabled": true, "banner_maintext": "Pinned elsewhere", "banner_version": "0.13.0" },
            { "banner_id": "matching", "banner_enabled": true, "banner_maintext": "Matching", "banner_min_version": "0.13.0", "banner_max_version": "0.15.0" }
        ] }));
        let mut user = || Ok(None);
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch_filter, &mut user, now, Some(0.0), Some("mac")).unwrap().content.main_text.as_deref(), Some("Matching"));
        let mut fetch_platform = |_name: &str| Ok(json!({ "banner_tips": [
            { "banner_id": "d", "banner_enabled": true, "banner_maintext": "Desktop", "banner_platform": "desktop" },
            { "banner_id": "w", "banner_enabled": true, "banner_maintext": "Web", "banner_platform": "web" },
            { "banner_id": "c", "banner_enabled": true, "banner_maintext": "Cli", "banner_platform": "cli" }
        ] }));
        let mut user = || Ok(None);
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch_platform, &mut user, now, Some(0.0), Some("mac")).unwrap().content.main_text.as_deref(), Some("Cli"));
        let mut fetch_time = |_name: &str| Ok(json!({ "banner_tips": [
            { "banner_id": "expired", "banner_enabled": true, "banner_maintext": "Expired", "banner_end_time": "2026-06-01T00:00:00+08:00" },
            { "banner_id": "future", "banner_enabled": true, "banner_maintext": "Future", "banner_start_time": "2026-07-01T00:00:00+08:00" },
            { "banner_id": "current", "banner_enabled": true, "banner_maintext": "Current", "banner_start_time": "2026-06-01T00:00:00+08:00", "banner_end_time": "2026-06-30T00:00:00+08:00" }
        ] }));
        let mut user = || Ok(None);
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch_time, &mut user, now, Some(0.0), Some("mac")).unwrap().content.main_text.as_deref(), Some("Current"));
        let mut fetch_audience = |_name: &str| Ok(json!({ "banner_tips": [
            { "banner_id": "tiers", "banner_enabled": true, "banner_maintext": "Other tiers", "kfc_audience": { "login": "all", "tiers": [15, 20], "region": "all" } },
            { "banner_id": "anon", "banner_enabled": true, "banner_maintext": "Anonymous only", "kfc_audience": { "login": "anonymous" } },
            { "banner_id": "oversea", "banner_enabled": true, "banner_maintext": "Oversea only", "kfc_audience": { "region": "oversea" } },
            { "banner_id": "mine", "banner_enabled": true, "banner_maintext": "Mine", "kfc_audience": { "login": "logged_in", "tiers": [27], "region": "cn" } }
        ] }));
        let mut user = || Ok(Some(json!({ "kind": "ok", "userInfo": { "userLevel": 27, "goodsVersion": 1, "region": "REGION_CN" } })));
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch_audience, &mut user, now, Some(0.0), Some("mac")).unwrap().content.main_text.as_deref(), Some("Mine"));
        let mut fetch_fail = |_name: &str| Ok(json!({ "banner_tips": [
            { "banner_id": "members", "banner_enabled": true, "banner_maintext": "Members", "kfc_audience": { "login": "logged_in" } },
            { "banner_id": "everyone", "banner_enabled": true, "banner_maintext": "Everyone" }
        ] }));
        let mut user_err = || Err("credential storage broken".to_string());
        assert_eq!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch_fail, &mut user_err, now, Some(0.0), Some("mac")).unwrap().id, "everyone");
        let mut fetch_missing = |_name: &str| Ok(json!({}));
        let mut user = || Ok(None);
        assert!(select_resource_config_item(&def, "0.14.0", &dir, &mut fetch_missing, &mut user, now, Some(0.0), Some("mac")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
