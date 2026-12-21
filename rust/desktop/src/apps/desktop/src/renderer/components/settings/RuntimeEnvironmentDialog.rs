//! Runtime environment dialog logic (renderer/settings/RuntimeEnvironmentDialog.vue + useRuntimeEnvironment.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::BTreeMap;

pub type RuntimeEnvironmentOverrides = BTreeMap<String, String>;

pub fn format_runtime_environment_overrides(overrides: &RuntimeEnvironmentOverrides) -> String {
    if overrides.is_empty() {
        return String::new();
    }
    let mut text = serde_json::to_string_pretty(overrides).unwrap_or_else(|_| "{}".to_string());
    text.push('\n');
    text
}

pub fn parse_draft_overrides_preview(raw_json: &str) -> Option<RuntimeEnvironmentOverrides> {
    let trimmed = raw_json.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Some(RuntimeEnvironmentOverrides::new());
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    let obj = parsed.as_object()?;
    let only_envelope = obj
        .keys()
        .all(|key| key == "enabled" || key == "overrides");
    let source = if obj.contains_key("overrides") && only_envelope {
        obj.get("overrides")?.as_object()?
    } else {
        obj
    };
    let mut result = RuntimeEnvironmentOverrides::new();
    for (key, item) in source {
        if !shared_runtime_environment::is_runtime_environment_key(key) {
            return None;
        }
        if item.is_null() {
            continue;
        }
        let value = item.as_str()?.trim();
        if value.is_empty() {
            continue;
        }
        let normalized = if key == "KIMI_CODE_HOME" {
            shared_runtime_environment::normalize_portable_home_syntax(value)
                .unwrap_or_else(|| value.to_string())
        } else {
            value.to_string()
        };
        result.insert(key.clone(), normalized);
    }
    Some(result)
}

pub fn same_runtime_overrides(
    left: Option<&RuntimeEnvironmentOverrides>,
    right: &RuntimeEnvironmentOverrides,
) -> bool {
    let Some(left) = left else {
        return false;
    };
    shared_runtime_environment::RUNTIME_ENVIRONMENT_KEYS
        .iter()
        .all(|key| left.get(*key) == right.get(*key))
}

#[cfg(test)]
mod tests {
        use super::{format_runtime_environment_overrides, parse_draft_overrides_preview, same_runtime_overrides, RuntimeEnvironmentOverrides};

    #[core::prelude::v1::test]
    fn parses_envelopes_and_normalizes_home() {
        assert_eq!(parse_draft_overrides_preview("  "), Some(RuntimeEnvironmentOverrides::new()));
        let parsed = parse_draft_overrides_preview(
            r#"{"enabled": true, "overrides": {"KIMI_CODE_HOME": "$HOME/work", "KIMI_CODE_BASE_URL": " https://a.test "}}"#,
        )
        .unwrap();
        assert_eq!(parsed.get("KIMI_CODE_HOME").map(String::as_str), Some("~/work"));
        assert_eq!(parsed.get("KIMI_CODE_BASE_URL").map(String::as_str), Some("https://a.test"));
        assert!(parse_draft_overrides_preview("{\"UNKNOWN\": \"x\"}").is_none());
        assert!(parse_draft_overrides_preview("[]").is_none());
    }

    #[core::prelude::v1::test]
    fn formats_and_compares_overrides() {
        let mut map = RuntimeEnvironmentOverrides::new();
        assert_eq!(format_runtime_environment_overrides(&map), "");
        map.insert("KIMI_CODE_HOME".into(), "~/x".into());
        assert_eq!(
            format_runtime_environment_overrides(&map),
            "{\n  \"KIMI_CODE_HOME\": \"~/x\"\n}\n"
        );
        assert!(same_runtime_overrides(Some(&map), &map));
        assert!(!same_runtime_overrides(None, &map));
    }
}