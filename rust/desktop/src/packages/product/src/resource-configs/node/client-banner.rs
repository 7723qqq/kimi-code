//! Port of `packages/product/src/resource-configs/node/client-banner.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use super::super::common::definition::{ResourceConfigDefinition, ResourceConfigItem};
use super::super::common::rules::{
    non_empty_string, parse_resource_config_display, parse_resource_config_systems,
    parse_resource_config_time, parse_resource_config_ttl_hours, trimmed_text,
    ResourceConfigDisplay, ResourceConfigRules,
};

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/node/client-banner.ts";
pub const TS_LINES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct ClientBanner {
    pub key: String,
    pub tag: Option<String>,
    pub main_text: Option<String>,
    pub sub_text: Option<String>,
    pub display: ResourceConfigDisplay,
    pub ttl_hours: Option<f64>,
}

fn meets_cli_platform(value: Option<&Value>) -> bool {
    let Some(Value::String(text)) = value else { return true };
    let platform = text.trim().to_lowercase();
    platform.is_empty() || platform == "all" || platform == "cli"
}

fn client_banner_items(config: &Value) -> Vec<Value> {
    config
        .as_object()
        .and_then(|obj| obj.get("banner_tips"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn parse_client_banner_item(raw: &Value) -> Option<ResourceConfigItem<ClientBanner>> {
    if !raw.is_object() {
        return None;
    }
    if raw.get("banner_enabled") != Some(&Value::Bool(true)) {
        return None;
    }
    let key = trimmed_text(raw.get("banner_id"))?;
    if !meets_cli_platform(raw.get("banner_platform")) {
        return None;
    }
    let tag = trimmed_text(raw.get("banner_title"));
    let main_text = trimmed_text(raw.get("banner_maintext"));
    if tag.is_none() && main_text.is_none() {
        return None;
    }
    let display = parse_resource_config_display(raw.get("banner_display"));
    let ttl_hours = if display == ResourceConfigDisplay::Cooldown {
        Some(parse_resource_config_ttl_hours(raw.get("banner_display_ttl_hours")))
    } else {
        None
    };
    let rules = ResourceConfigRules {
        min_version: non_empty_string(raw.get("banner_min_version")),
        max_version: non_empty_string(raw.get("banner_max_version")),
        exact_version: non_empty_string(raw.get("banner_version")),
        systems: parse_resource_config_systems(raw.get("banner_system")),
        start_time: parse_resource_config_time(raw.get("banner_start_time")),
        end_time: parse_resource_config_time(raw.get("banner_end_time")),
        audience: raw.get("kfc_audience").cloned().unwrap_or(Value::Null),
        display,
        ttl_hours,
    };
    let content = ClientBanner {
        key: key.clone(),
        tag,
        main_text,
        sub_text: trimmed_text(raw.get("banner_subtext")),
        display,
        ttl_hours,
    };
    Some(ResourceConfigItem { id: key, rules, content })
}

pub fn client_banner_definition() -> ResourceConfigDefinition<ClientBanner> {
    ResourceConfigDefinition {
        name: "client_banner",
        client: "cli",
        select: "random",
        items: client_banner_items,
        parse: parse_client_banner_item,
    }
}

fn is_record(value: &serde_json::Value) -> bool {
    value.is_object()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tip(overrides: Value) -> Value {
        let mut base = json!({ "banner_id": "test-banner", "banner_enabled": true, "banner_maintext": "Main" });
        if let (Some(base_obj), Some(over_obj)) = (base.as_object_mut(), overrides.as_object()) {
            for (k, v) in over_obj {
                base_obj.insert(k.clone(), v.clone());
            }
        }
        base
    }

    #[core::prelude::v1::test]
    fn parses_enabled_tips_and_fields() {
        let def = client_banner_definition();
        let raw = tip(json!({
            "banner_title": "New",
            "banner_maintext": "Active",
            "banner_subtext": "Details",
        }));
        let item = def.parse(&raw).unwrap();
        assert_eq!(item.id, "test-banner");
        assert_eq!(item.content.tag.as_deref(), Some("New"));
        assert_eq!(item.content.main_text.as_deref(), Some("Active"));
        assert_eq!(item.content.sub_text.as_deref(), Some("Details"));
        assert_eq!(item.content.display, ResourceConfigDisplay::Always);
        assert_eq!(item.content.ttl_hours, None);

        assert!(def.parse(&json!("garbage")).is_none());
        assert!(def.parse(&tip(json!({ "banner_enabled": false }))).is_none());
        assert!(def.parse(&tip(json!({ "banner_enabled": "yes" }))).is_none());
        let title_only = def.parse(&tip(json!({ "banner_title": "Title only", "banner_maintext": "" }))).unwrap();
        assert_eq!(title_only.content.tag.as_deref(), Some("Title only"));
        assert_eq!(title_only.content.main_text, None);
        assert!(def.parse(&tip(json!({ "banner_title": "", "banner_maintext": "" }))).is_none());
        assert!(def.parse(&tip(json!({ "banner_id": "   " }))).is_none());
    }

    #[core::prelude::v1::test]
    fn filters_platform_systems_and_versions() {
        let def = client_banner_definition();
        assert!(def.parse(&tip(json!({ "banner_platform": "desktop" }))).is_none());
        assert!(def.parse(&tip(json!({ "banner_platform": "web" }))).is_none());
        assert!(def.parse(&tip(json!({ "banner_platform": "cli" }))).is_some());
        assert!(def.parse(&tip(json!({ "banner_platform": " CLI " }))).is_some());
        assert!(def.parse(&tip(json!({ "banner_max_version": "not-a-version" }))).is_some());
        let item = def.parse(&tip(json!({ "banner_system": [" MAC "] }))).unwrap();
        assert_eq!(item.rules.systems, Some(vec!["mac".to_string()]));
        let ignored = def.parse(&tip(json!({ "banner_system": [42, "mac"] }))).unwrap();
        assert_eq!(ignored.rules.systems, Some(vec!["mac".to_string()]));
        let none_rules = def.parse(&tip(json!({ "banner_system": [42] }))).unwrap();
        assert_eq!(none_rules.rules.systems, None);
    }

    #[core::prelude::v1::test]
    fn parses_cooldown_display_and_ttl() {
        let def = client_banner_definition();
        let item = def.parse(&tip(json!({ "banner_id": "c", "banner_display": "cooldown", "banner_display_ttl_hours": 72 }))).unwrap();
        assert_eq!(item.content.display, ResourceConfigDisplay::Cooldown);
        assert_eq!(item.content.ttl_hours, Some(72.0));
        assert_eq!(item.rules.ttl_hours, Some(72.0));
        let fallback = def.parse(&tip(json!({ "banner_display": "cooldown", "banner_display_ttl_hours": 0 }))).unwrap();
        assert_eq!(fallback.content.ttl_hours, Some(24.0));
        let always = def.parse(&tip(json!({ "banner_display": "24h" }))).unwrap();
        assert_eq!(always.content.display, ResourceConfigDisplay::Always);
        assert_eq!(always.content.ttl_hours, None);
    }

    #[core::prelude::v1::test]
    fn lists_banner_tips_only() {
        let def = client_banner_definition();
        assert!(def.items(&json!({})).is_empty());
        assert!(def.items(&json!({ "banner_tips": "nope" })).is_empty());
        assert_eq!(def.items(&json!({ "banner_tips": [1] })).len(), 1);
    }
}
