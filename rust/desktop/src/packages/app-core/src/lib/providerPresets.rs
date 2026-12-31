//! Port of packages/app-core/src/lib/providerPresets.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::Value;

use super::provider_form::provider_id_valid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderPreset {
    pub key: &'static str,
    pub catalog_id: &'static str,
    pub catalog_ids: &'static [&'static str],
    pub provider_id: Option<&'static str>,
    pub prefer_preset_name: bool,
    pub name_key: &'static str,
    pub desc_key: &'static str,
    pub icon: &'static str,
    pub tag_key: &'static str,
}

pub const PROVIDER_PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        key: "kimi-for-coding", catalog_id: "kimi-for-coding",
        catalog_ids: &["kimi-code-plan-cn", "kimi-for-coding"], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.kimiForCoding.name", desc_key: "providers.presets.kimiForCoding.desc",
        icon: "kimi", tag_key: "providers.tags.codingPlan",
    },
    ProviderPreset {
        key: "kimi-global", catalog_id: "kimi-code-plan-global",
        catalog_ids: &["kimi-code-plan-global", "kimi-for-coding-global"], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.kimiForCodingGlobal.name", desc_key: "providers.presets.kimiForCodingGlobal.desc",
        icon: "kimi", tag_key: "providers.tags.codingPlan",
    },
    ProviderPreset {
        key: "zai-intl", catalog_id: "zai-coding-plan", catalog_ids: &[], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.zaiIntl.name", desc_key: "providers.presets.zaiIntl.desc",
        icon: "zai", tag_key: "providers.tags.codingPlan",
    },
    ProviderPreset {
        key: "zai-cn", catalog_id: "zhipuai-coding-plan", catalog_ids: &[], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.zaiCn.name", desc_key: "providers.presets.zaiCn.desc",
        icon: "zhipu", tag_key: "providers.tags.codingPlan",
    },
    ProviderPreset {
        key: "deepseek", catalog_id: "deepseek", catalog_ids: &[], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.deepseek.name", desc_key: "providers.presets.deepseek.desc",
        icon: "deepseek", tag_key: "providers.tags.paygo",
    },
    ProviderPreset {
        key: "minimax-intl", catalog_id: "minimax-coding-plan", catalog_ids: &[], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.minimaxIntl.name", desc_key: "providers.presets.minimaxIntl.desc",
        icon: "minimax", tag_key: "providers.tags.tokenPlan",
    },
    ProviderPreset {
        key: "minimax-cn", catalog_id: "minimax-cn-coding-plan", catalog_ids: &[], provider_id: None, prefer_preset_name: false,
        name_key: "providers.presets.minimaxCn.name", desc_key: "providers.presets.minimaxCn.desc",
        icon: "minimax", tag_key: "providers.tags.tokenPlan",
    },
    ProviderPreset {
        key: "alibaba-intl", catalog_id: "alibaba-coding-plan", catalog_ids: &[],
        provider_id: Some("alibaba-coding-plan"), prefer_preset_name: true,
        name_key: "providers.presets.alibabaIntl.name", desc_key: "providers.presets.alibabaIntl.desc",
        icon: "qwen", tag_key: "providers.tags.codingPlan",
    },
    ProviderPreset {
        key: "alibaba-cn", catalog_id: "alibaba-coding-plan-cn", catalog_ids: &[],
        provider_id: Some("alibaba-coding-plan-cn"), prefer_preset_name: true,
        name_key: "providers.presets.alibabaCn.name", desc_key: "providers.presets.alibabaCn.desc",
        icon: "qwen", tag_key: "providers.tags.codingPlan",
    },
];

const KIMI_CODING_ENDPOINTS: &[(&str, &str)] = &[
    ("kimi-code-plan-cn", "https://api.kimi.com/coding/v1"),
    ("kimi-code-plan-global", "https://api.kimi.ai/coding/v1"),
    ("kimi-for-coding", "https://api.kimi.com/coding/v1"),
    ("kimi-for-coding-global", "https://api.kimi.ai/coding/v1"),
];

pub fn kimiCodingProviderFor(catalog_id: &str) -> Option<(&'static str, &'static str)> {
    KIMI_CODING_ENDPOINTS
        .iter()
        .find(|(id, _)| *id == catalog_id)
        .map(|(_, url)| ("kimi", *url))
}

pub fn catalogNameToProviderId(name: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars().peekable();
    let mut depth = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '(' {
            depth += 1;
            out.push(' ');
        } else if ch == ')' && depth > 0 {
            depth -= 1;
            out.push(' ');
        } else if depth == 0 {
            if ch.is_alphanumeric() || ch == '-' || ch == '_' || ch == ' ' {
                out.push(ch);
            } else {
                out.push(' ');
            }
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if provider_id_valid(&cleaned) {
        cleaned
    } else {
        fallback.to_string()
    }
}

pub fn presetProviderId(preset: &ProviderPreset, entry_name: Option<&str>) -> String {
    match preset.provider_id {
        Some(id) => id.to_string(),
        None => catalogNameToProviderId(entry_name.unwrap_or(""), preset.catalog_id),
    }
}

pub fn presetDisplayName(preset: &ProviderPreset, entry_name: Option<&str>, fallback: &str) -> String {
    if preset.prefer_preset_name {
        fallback.to_string()
    } else {
        entry_name.unwrap_or(fallback).to_string()
    }
}

fn preset_candidate_ids(preset: &ProviderPreset) -> Vec<&'static str> {
    let mut ids = vec![preset.catalog_id];
    ids.extend_from_slice(preset.catalog_ids);
    ids
}

fn entry_id(entry: &Value) -> &str {
    entry.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn presetCatalogEntry<'a>(preset: &ProviderPreset, entries: &'a [Value]) -> Option<&'a Value> {
    for id in preset.catalog_ids {
        if let Some(found) = entries.iter().find(|e| entry_id(e) == *id) {
            return Some(found);
        }
    }
    entries.iter().find(|e| entry_id(e) == preset.catalog_id)
}

pub fn presetCatalogId(preset: &ProviderPreset, entries: &[Value]) -> String {
    presetCatalogEntry(preset, entries)
        .map(|e| entry_id(e).to_string())
        .unwrap_or_else(|| preset.catalog_id.to_string())
}

pub fn matchProviderPreset(provider_id: &str, catalog_entries: Option<&[Value]>) -> Option<&'static ProviderPreset> {
    PROVIDER_PRESETS.iter().find(|p| {
        for id in preset_candidate_ids(p) {
            if id == provider_id {
                return true;
            }
            if let Some(entry) = catalog_entries
                .and_then(|entries| entries.iter().find(|e| entry_id(e) == id))
            {
                let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
                if catalogNameToProviderId(name, entry_id(entry)) == provider_id {
                    return true;
                }
            }
        }
        false
    })
}

fn host_of(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let (default_port, rest) = if lower.starts_with("http://") {
        (":80", &url["http://".len()..])
    } else if lower.starts_with("https://") {
        (":443", &url["https://".len()..])
    } else {
        return None;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() {
        return None;
    }
    let host = authority.rsplit('@').next().unwrap_or(authority).to_ascii_lowercase();
    Some(host.strip_suffix(default_port).unwrap_or(&host).to_string())
}

pub fn matchProviderPresetByBaseUrl(
    base_url: Option<&str>,
    catalog_entries: &[Value],
) -> Option<&'static ProviderPreset> {
    let base_url = base_url?.trim();
    if base_url.is_empty() {
        return None;
    }
    let host = host_of(base_url)?;
    PROVIDER_PRESETS.iter().find(|p| {
        for id in preset_candidate_ids(p) {
            if let Some((_, override_url)) = kimiCodingProviderFor(id) {
                if host_of(override_url).as_deref() == Some(host.as_str()) {
                    return true;
                }
            }
            if let Some(entry) = catalog_entries.iter().find(|e| entry_id(e) == id) {
                if let Some(entry_url) = entry.get("baseUrl").and_then(Value::as_str) {
                    if host_of(entry_url).as_deref() == Some(host.as_str()) {
                        return true;
                    }
                }
            }
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn matches_presets_and_endpoints() {
        assert_eq!(kimiCodingProviderFor("kimi-for-coding").map(|(_, u)| u), Some("https://api.kimi.com/coding/v1"));
        assert!(kimiCodingProviderFor("nope").is_none());
        assert_eq!(catalogNameToProviderId("Kimi (CN) Pro!", "fallback"), "Kimi Pro");
        let entries = vec![json!({"id": "kimi-for-coding", "name": "Kimi For Coding", "baseUrl": "https://api.kimi.com/coding/v1"})];
        assert_eq!(matchProviderPreset("Kimi For Coding", Some(&entries)).map(|p| p.key), Some("kimi-for-coding"));
        assert_eq!(matchProviderPreset("alibaba-coding-plan", None).map(|p| p.key), Some("alibaba-intl"));
        assert_eq!(matchProviderPresetByBaseUrl(Some("https://api.kimi.ai/coding/v1/x"), &[]).map(|p| p.key), Some("kimi-global"));
        let p = &PROVIDER_PRESETS[7];
        assert_eq!(presetDisplayName(p, Some("Alibaba"), "Alibaba Code"), "Alibaba Code");
        assert_eq!(presetProviderId(p, None), "alibaba-coding-plan");
    }
}