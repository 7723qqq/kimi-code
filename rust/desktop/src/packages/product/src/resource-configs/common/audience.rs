//! Port of `packages/product/src/resource-configs/common/audience.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/common/audience.ts";
pub const TS_LINES: usize = 66;

#[derive(Clone, Debug, PartialEq)]
pub struct ResourceConfigAudience {
    pub login: String,
    pub user_level: Option<f64>,
    pub goods_version: Option<f64>,
    pub account_region: Option<String>,
}

impl ResourceConfigAudience {
    pub fn anonymous() -> Self {
        Self { login: "anonymous".to_string(), user_level: None, goods_version: None, account_region: None }
    }

    pub fn unknown() -> Self {
        Self { login: "unknown".to_string(), user_level: None, goods_version: None, account_region: None }
    }
}

fn normalize_enum_value(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim().to_lowercase();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn meets_login(value: Option<&Value>, audience: &ResourceConfigAudience) -> bool {
    let login = normalize_enum_value(value);
    match login.as_deref() {
        None | Some("all") => true,
        Some("logged_in") | Some("anonymous") => audience.login == login.unwrap(),
        Some(_) => false,
    }
}

fn parse_tier(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    if !number.is_finite() {
        return None;
    }
    Some(number.trunc())
}

fn meets_tiers(value: Option<&Value>, audience: &ResourceConfigAudience) -> bool {
    let Some(value) = value else { return true };
    if value.is_null() {
        return true;
    }
    let Some(items) = value.as_array() else { return true };
    let tiers: Vec<f64> = items.iter().filter_map(parse_tier).collect();
    if tiers.is_empty() {
        return true;
    }
    let Some(level) = audience.user_level else { return false };
    let level = level.trunc();
    tiers.iter().any(|tier| *tier == level)
}

fn meets_goods_version(value: Option<&Value>, audience: &ResourceConfigAudience) -> bool {
    let Some(value) = value else { return true };
    if value.is_null() {
        return true;
    }
    let Some(number) = value.as_f64() else { return false };
    if !number.is_finite() {
        return false;
    }
    let version = number.trunc();
    if version != 1.0 && version != 2.0 {
        return false;
    }
    audience.goods_version == Some(version)
}

fn meets_region(value: Option<&Value>, audience: &ResourceConfigAudience) -> bool {
    let region = normalize_enum_value(value);
    match region.as_deref() {
        None | Some("all") => true,
        Some("cn") | Some("oversea") => {
            audience.account_region.as_deref() == Some(region.unwrap().as_str())
        }
        Some(_) => false,
    }
}

pub fn meets_resource_config_audience(raw: &Value, audience: &ResourceConfigAudience) -> bool {
    if raw.is_null() {
        return true;
    }
    let Value::Object(kfc) = raw else { return false };
    meets_login(kfc.get("login"), audience)
        && meets_tiers(kfc.get("tiers"), audience)
        && meets_goods_version(kfc.get("goods_version"), audience)
        && meets_region(kfc.get("region"), audience)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn logged_in() -> ResourceConfigAudience {
        ResourceConfigAudience {
            login: "logged_in".into(),
            user_level: Some(27.0),
            goods_version: Some(1.0),
            account_region: Some("cn".into()),
        }
    }

    #[core::prelude::v1::test]
    fn matches_absent_or_null_and_rejects_malformed() {
        for ctx in [logged_in(), ResourceConfigAudience::anonymous(), ResourceConfigAudience::unknown()] {
            assert!(meets_resource_config_audience(&Value::Null, &ctx));
            assert!(!meets_resource_config_audience(&json!("all"), &ctx));
            assert!(!meets_resource_config_audience(&json!(42), &ctx));
            assert!(!meets_resource_config_audience(&json!([]), &ctx));
        }
    }

    #[core::prelude::v1::test]
    fn login_and_region_constraints() {
        let li = logged_in();
        let anon = ResourceConfigAudience::anonymous();
        let unknown = ResourceConfigAudience::unknown();
        for value in [Value::Null, json!(""), json!("all")] {
            assert!(meets_resource_config_audience(&json!({ "login": value }), &li));
        }
        assert!(meets_resource_config_audience(&json!({ "login": "logged_in" }), &li));
        assert!(!meets_resource_config_audience(&json!({ "login": "logged_in" }), &anon));
        assert!(!meets_resource_config_audience(&json!({ "login": "logged_in" }), &unknown));
        assert!(meets_resource_config_audience(&json!({ "login": "anonymous" }), &anon));
        assert!(!meets_resource_config_audience(&json!({ "login": "vip" }), &li));
        assert!(meets_resource_config_audience(&json!({ "region": " CN " }), &li));
        assert!(!meets_resource_config_audience(&json!({ "region": "oversea" }), &li));
        assert!(!meets_resource_config_audience(&json!({ "region": "cn" }), &anon));
        assert!(!meets_resource_config_audience(&json!({ "region": "mars" }), &li));
    }

    #[core::prelude::v1::test]
    fn tiers_and_goods_version_constraints() {
        let li = logged_in();
        let anon = ResourceConfigAudience::anonymous();
        assert!(meets_resource_config_audience(&json!({ "tiers": [15, 27] }), &li));
        assert!(!meets_resource_config_audience(&json!({ "tiers": [15, 20] }), &li));
        assert!(!meets_resource_config_audience(&json!({ "tiers": [27] }), &anon));
        assert!(meets_resource_config_audience(&json!({ "tiers": ["x", 27] }), &li));
        assert!(meets_resource_config_audience(&json!({ "tiers": ["x"] }), &li));
        assert!(meets_resource_config_audience(&json!({ "tiers": "paid" }), &li));
        assert!(meets_resource_config_audience(&json!({ "goods_version": 1 }), &li));
        assert!(!meets_resource_config_audience(&json!({ "goods_version": 2 }), &li));
        assert!(!meets_resource_config_audience(&json!({ "goods_version": 1 }), &anon));
        assert!(!meets_resource_config_audience(&json!({ "goods_version": 3 }), &li));
        assert!(!meets_resource_config_audience(&json!({ "goods_version": "1" }), &li));
        let audience = json!({ "login": "logged_in", "tiers": [27], "goods_version": 1, "region": "cn" });
        assert!(meets_resource_config_audience(&audience, &li));
        assert!(!meets_resource_config_audience(&audience, &anon));
    }
}
