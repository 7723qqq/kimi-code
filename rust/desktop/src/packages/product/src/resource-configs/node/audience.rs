//! Port of `packages/product/src/resource-configs/node/audience.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use super::super::common::audience::ResourceConfigAudience;

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/node/audience.ts";
pub const TS_LINES: usize = 20;

fn map_account_region(region: &str) -> Option<String> {
    match region.trim().to_uppercase().as_str() {
        "REGION_CN" => Some("cn".to_string()),
        "REGION_OVERSEA" => Some("oversea".to_string()),
        _ => None,
    }
}

pub fn audience_from_user_info(result: Option<&Value>) -> ResourceConfigAudience {
    let Some(result) = result else {
        return ResourceConfigAudience::anonymous();
    };
    if result.is_null() {
        return ResourceConfigAudience::anonymous();
    }
    if result.get("kind").and_then(Value::as_str) == Some("error") {
        let status = result.get("status").and_then(Value::as_f64);
        let rejected = matches!(status, Some(401.0) | Some(402.0) | Some(403.0));
        return if rejected {
            ResourceConfigAudience::anonymous()
        } else {
            ResourceConfigAudience::unknown()
        };
    }
    let Some(user_info) = result.get("userInfo") else {
        return ResourceConfigAudience::anonymous();
    };
    let user_level = user_info.get("userLevel").and_then(Value::as_f64);
    let goods_version = user_info.get("goodsVersion").and_then(Value::as_f64);
    let account_region = user_info
        .get("region")
        .and_then(Value::as_str)
        .and_then(map_account_region);
    ResourceConfigAudience {
        login: "logged_in".to_string(),
        user_level,
        goods_version,
        account_region,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok(user_info: Value) -> Value {
        json!({
            "kind": "ok",
            "userInfo": user_info
        })
    }

    #[core::prelude::v1::test]
    fn maps_user_info_and_error_results() {
        assert_eq!(audience_from_user_info(None), ResourceConfigAudience::anonymous());
        assert_eq!(audience_from_user_info(Some(&Value::Null)), ResourceConfigAudience::anonymous());
        let logged = audience_from_user_info(Some(&ok(json!({ "userLevel": 27, "goodsVersion": 1, "region": "REGION_CN" }))));
        assert_eq!(logged, ResourceConfigAudience {
            login: "logged_in".into(),
            user_level: Some(27.0),
            goods_version: Some(1.0),
            account_region: Some("cn".into()),
        });
        let unknown_region = audience_from_user_info(Some(&ok(json!({ "userLevel": 10, "region": "REGION_SOMEWHERE" }))));
        assert_eq!(unknown_region, ResourceConfigAudience {
            login: "logged_in".into(),
            user_level: Some(10.0),
            goods_version: None,
            account_region: None,
        });
        let oversea = audience_from_user_info(Some(&ok(json!({ "userLevel": 10, "region": "REGION_OVERSEA" }))));
        assert_eq!(oversea.account_region.as_deref(), Some("oversea"));
        for status in [401, 402, 403] {
            assert_eq!(
                audience_from_user_info(Some(&json!({ "kind": "error", "status": status, "message": "denied" }))),
                ResourceConfigAudience::anonymous()
            );
        }
        assert_eq!(
            audience_from_user_info(Some(&json!({ "kind": "error", "status": 500, "message": "boom" }))),
            ResourceConfigAudience::unknown()
        );
        assert_eq!(
            audience_from_user_info(Some(&json!({ "kind": "error", "message": "timeout" }))),
            ResourceConfigAudience::unknown()
        );
    }
}
