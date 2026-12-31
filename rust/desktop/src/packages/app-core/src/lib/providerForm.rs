//! Port of packages/app-core/src/lib/providerForm.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Map, Value};

pub const MANAGED_KIMI_CODE_PROVIDER_ID: &str = "managed:kimi-code";
pub const PROVIDER_TYPES: &[&str] = &[
    "kimi",
    "openai",
    "openai_responses",
    "anthropic",
    "google-genai",
    "vertexai",
];
pub const MODEL_PROTOCOLS: &[&str] = &["anthropic", "openai", "openai_responses"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelRow {
    pub model: String,
    pub max_context_size: String,
    pub display_name: String,
    pub capabilities: Vec<String>,
    pub support_efforts: Vec<String>,
    pub default_effort: Option<String>,
    pub off_effort: Option<String>,
    pub adaptive_thinking: Option<bool>,
    pub protocol: Option<String>,
    pub base_url: String,
    pub max_input_size: Option<f64>,
    pub max_output_size: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderFormState {
    pub id: String,
    pub display_name: Option<String>,
    pub provider_type: String,
    pub api_key: String,
    pub api_key_env: Option<String>,
    pub custom_headers: Option<String>,
    pub env: Option<String>,
    pub base_url: String,
    pub default_model: Option<String>,
    pub models: Vec<ModelRow>,
}

pub fn formatKeyValueLines(value: Option<&Map<String, Value>>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    value
        .iter()
        .map(|(k, v)| format!("{k}={}", v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn parseKeyValueLines(text: Option<&str>) -> Option<Map<String, Value>> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in text.unwrap_or("").split('\n') {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        entries.push((key.to_string(), value.trim().to_string()));
    }
    if entries.is_empty() {
        return None;
    }
    let mut map = Map::new();
    for (k, v) in entries {
        map.insert(k, Value::String(v));
    }
    Some(map)
}

pub fn emptyModelRow() -> ModelRow {
    ModelRow {
        model: String::new(),
        max_context_size: String::new(),
        display_name: String::new(),
        capabilities: vec!["tool_use".to_string(), "thinking".to_string()],
        support_efforts: Vec::new(),
        default_effort: None,
        off_effort: None,
        adaptive_thinking: Some(true),
        protocol: None,
        base_url: String::new(),
        max_input_size: None,
        max_output_size: None,
    }
}

fn string_array(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub fn providerModelRows(provider_id: &str, config_models: Option<&Value>) -> Vec<ModelRow> {
    let mut rows = Vec::new();
    let Some(Value::Object(config_models)) = config_models else {
        return rows;
    };
    for raw in config_models.values() {
        let Value::Object(record) = raw else {
            continue;
        };
        if record.get("provider").and_then(Value::as_str) != Some(provider_id) {
            continue;
        }
        let protocol = record
            .get("protocol")
            .and_then(Value::as_str)
            .filter(|p| MODEL_PROTOCOLS.contains(p))
            .map(str::to_string);
        let overridden_name = record
            .get("overrides")
            .and_then(Value::as_object)
            .and_then(|o| o.get("displayName"))
            .and_then(Value::as_str);
        let display_name = overridden_name
            .or_else(|| record.get("displayName").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();
        let num_string = |key: &str| {
            record
                .get(key)
                .and_then(Value::as_f64)
                .map(|n| {
                    if n.fract() == 0.0 {
                        format!("{}", n as i64)
                    } else {
                        n.to_string()
                    }
                })
                .unwrap_or_default()
        };
        rows.push(ModelRow {
            model: record.get("model").and_then(Value::as_str).unwrap_or("").to_string(),
            max_context_size: num_string("maxContextSize"),
            display_name,
            base_url: record.get("baseUrl").and_then(Value::as_str).unwrap_or("").to_string(),
            capabilities: string_array(record.get("capabilities")),
            support_efforts: string_array(record.get("supportEfforts")),
            adaptive_thinking: record.get("adaptiveThinking").and_then(Value::as_bool),
            protocol,
            max_input_size: record.get("maxInputSize").and_then(Value::as_f64),
            max_output_size: record.get("maxOutputSize").and_then(Value::as_f64),
            default_effort: record.get("defaultEffort").and_then(Value::as_str).map(str::to_string),
            off_effort: record.get("offEffort").and_then(Value::as_str).map(str::to_string),
        });
    }
    rows
}

fn is_id_start(c: char) -> bool {
    c.is_alphanumeric()
}

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_' || c == ' '
}

pub fn provider_id_valid(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_id_start(first) && chars.all(is_id_char)
}

pub fn providerIdFromName(name: &str, taken_ids: &std::collections::HashSet<String>) -> String {
    if name.trim().is_empty() {
        return String::new();
    }
    let mut cleaned = String::new();
    for ch in name.chars() {
        if is_id_char(ch) {
            cleaned.push(ch);
        } else {
            cleaned.push(' ');
        }
    }
    let cleaned = cleaned.trim_start_matches(['-', '_', ' ']);
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let base = if provider_id_valid(&cleaned) {
        cleaned
    } else {
        "provider".to_string()
    };
    if !taken_ids.contains(&base) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !taken_ids.contains(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

pub fn importedProviderDisplayName(name: &str, id: &str, existing: bool, name_edited: bool) -> Option<String> {
    if existing && !name_edited {
        return None;
    }
    let trimmed = name.trim();
    if trimmed != id {
        return Some(trimmed.to_string());
    }
    if existing {
        Some(String::new())
    } else {
        None
    }
}

pub fn adaptBaseUrlForType(base_url: &str, provider_type: &str) -> String {
    if provider_type == "anthropic" {
        let stripped = base_url.strip_suffix('/').unwrap_or(base_url);
        stripped.strip_suffix("/v1").unwrap_or(stripped).to_string()
    } else {
        base_url.to_string()
    }
}

pub fn catalogModelToRow(model: &Value) -> ModelRow {
    let max_ctx = model.get("maxContextSize").and_then(Value::as_f64).unwrap_or(0.0);
    let capabilities = match model.get("capabilities") {
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => vec!["tool_use".to_string(), "thinking".to_string()],
    };
    let support_efforts = match model.get("supportEfforts") {
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    };
    let max_output_size = model.get("maxOutputSize").and_then(Value::as_f64);
    let off_effort = model.get("offEffort").and_then(Value::as_str).map(str::to_string);
    ModelRow {
        model: model.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        max_context_size: if max_ctx > 0.0 {
            if max_ctx.fract() == 0.0 {
                format!("{}", max_ctx as i64)
            } else {
                max_ctx.to_string()
            }
        } else {
            String::new()
        },
        display_name: model.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        capabilities,
        support_efforts,
        off_effort,
        max_output_size,
        adaptive_thinking: Some(true),
        base_url: String::new(),
        ..ModelRow::default()
    }
}

pub const MANAGED_MODEL_CAPABILITIES: &[&str] = &[
    "image_in",
    "video_in",
    "dynamically_loaded_tools",
];
const THINKING_CAPABILITIES: &[&str] = &["thinking", "always_thinking"];

/// TS `setManagedCapabilities`.
pub fn setManagedCapabilities(
    capabilities: &[String],
    enabled: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut next: Vec<String> = capabilities
        .iter()
        .filter(|cap| !MANAGED_MODEL_CAPABILITIES.contains(&cap.as_str()) || enabled.contains(*cap))
        .cloned()
        .collect();
    for &cap in MANAGED_MODEL_CAPABILITIES {
        if enabled.contains(cap) && !next.iter().any(|c| c == cap) {
            next.push(cap.to_string());
        }
    }
    next
}

fn set_thinking_capability(
    capabilities: &[String],
    declared: &std::collections::HashSet<String>,
) -> Vec<String> {
    let Some(&thinking) = THINKING_CAPABILITIES.iter().find(|cap| declared.contains(**cap)) else {
        return capabilities.to_vec();
    };
    let has_other = capabilities
        .iter()
        .any(|c| THINKING_CAPABILITIES.contains(&c.as_str()) && c != thinking);
    if capabilities.iter().any(|c| c == thinking) && !has_other {
        return capabilities.to_vec();
    }
    let mut next: Vec<String> = capabilities
        .iter()
        .filter(|c| !THINKING_CAPABILITIES.contains(&c.as_str()))
        .cloned()
        .collect();
    next.push(thinking.to_string());
    next
}

/// TS `normalizeEfforts`.
pub fn normalizeEfforts(values: &[String]) -> Vec<String> {
    let mut efforts = Vec::new();
    for value in values {
        for part in value.split([',', '，']) {
            let effort = part.trim().to_lowercase();
            if !effort.is_empty() && !efforts.iter().any(|e| e == &effort) {
                efforts.push(effort);
            }
        }
    }
    efforts
}

/// TS `flattenCatalogModels`.
pub fn flattenCatalogModels(providers: &[Value], preferred_provider_id: Option<&str>) -> Vec<Value> {
    let mut out = Vec::new();
    let collect = |match_preferred: bool, dst: &mut Vec<Value>| {
        for provider in providers {
            let id = provider.get("id").and_then(Value::as_str);
            let is_pref = preferred_provider_id.is_some() && id == preferred_provider_id;
            if is_pref != match_preferred {
                continue;
            }
            if let Some(models) = provider.get("models").and_then(Value::as_array) {
                dst.extend(models.iter().cloned());
            }
        }
    };
    collect(true, &mut out);
    collect(false, &mut out);
    out
}

fn model_id_tail(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// TS `findCatalogModel`.
pub fn findCatalogModel(models: &[Value], id: &str) -> Option<Value> {
    let key = id.trim().to_lowercase();
    if key.is_empty() {
        return None;
    }
    if let Some(exact) = models
        .iter()
        .find(|m| m.get("id").and_then(Value::as_str).map(|s| s.to_lowercase()) == Some(key.clone()))
    {
        return Some(exact.clone());
    }
    let tail = model_id_tail(&key);
    models
        .iter()
        .find(|m| {
            m.get("id")
                .and_then(Value::as_str)
                .map(|s| model_id_tail(&s.to_lowercase()).to_string())
                .as_deref()
                == Some(tail)
        })
        .cloned()
}

/// TS `applyCatalogDefaults`.
pub fn applyCatalogDefaults(row: &ModelRow, model: &Value, apply_capabilities: bool) -> ModelRow {
    let mut next = row.clone();
    let max_ctx = model.get("maxContextSize").and_then(Value::as_f64).unwrap_or(0.0);
    if row.max_context_size.trim().is_empty() && max_ctx > 0.0 {
        next.max_context_size = if max_ctx.fract() == 0.0 {
            format!("{}", max_ctx as i64)
        } else {
            max_ctx.to_string()
        };
    }
    if row.max_output_size.is_none() {
        next.max_output_size = model.get("maxOutputSize").and_then(Value::as_f64);
    }
    if row.support_efforts.is_empty() {
        if let Some(arr) = model.get("supportEfforts").and_then(Value::as_array) {
            next.support_efforts = arr.iter().filter_map(Value::as_str).map(str::to_string).collect();
        }
    }
    if row.off_effort.is_none() {
        next.off_effort = model.get("offEffort").and_then(Value::as_str).map(str::to_string);
    }
    if apply_capabilities {
        let declared: std::collections::HashSet<String> = model
            .get("capabilities")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let managed = setManagedCapabilities(&row.capabilities, &declared);
        next.capabilities = set_thinking_capability(&managed, &declared);
    }
    next
}

fn capabilities_for_row(row: &ModelRow) -> Vec<String> {
    let mut capabilities = row.capabilities.clone();
    if !row.support_efforts.is_empty()
        && !capabilities.iter().any(|cap| cap == "thinking")
        && !capabilities.iter().any(|cap| cap == "always_thinking")
    {
        capabilities.push("thinking".to_string());
    }
    capabilities
}

#[cfg(test)]
mod provider_form_parity_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_efforts_capabilities_and_catalog_defaults() {
        assert_eq!(
            normalizeEfforts(&["Low, High".into(), "high，medium".into()]),
            vec!["low", "high", "medium"]
        );
        let mut enabled = std::collections::HashSet::new();
        enabled.insert("image_in".to_string());
        enabled.insert("always_thinking".to_string());
        let row = ModelRow {
            model: "k2".into(),
            capabilities: vec!["tool_use".into(), "thinking".into(), "video_in".into()],
            ..ModelRow::default()
        };
        let model = json!({
            "id": "moonshot/k2",
            "maxContextSize": 128000,
            "maxOutputSize": 8192,
            "supportEfforts": ["low", "high"],
            "offEffort": "none",
            "capabilities": ["image_in", "always_thinking"]
        });
        let applied = applyCatalogDefaults(&row, &model, true);
        assert_eq!(applied.max_context_size, "128000");
        assert_eq!(applied.max_output_size, Some(8192.0));
        assert_eq!(applied.support_efforts, vec!["low", "high"]);
        assert_eq!(applied.off_effort.as_deref(), Some("none"));
        assert!(applied.capabilities.contains(&"image_in".to_string()));
        assert!(!applied.capabilities.contains(&"video_in".to_string()));
        assert!(applied.capabilities.contains(&"always_thinking".to_string()));
        assert!(!applied.capabilities.contains(&"thinking".to_string()));

        let providers = vec![
            json!({ "id": "a", "models": [{ "id": "a/foo" }] }),
            json!({ "id": "b", "models": [{ "id": "b/bar" }] }),
        ];
        let flat = flattenCatalogModels(&providers, Some("b"));
        assert_eq!(flat[0]["id"], "b/bar");
        assert_eq!(findCatalogModel(&flat, "foo").unwrap()["id"], "a/foo");
    }
}

pub fn validateProviderForm(
    state: &ProviderFormState,
    require_api_key: bool,
    require_base_url: bool,
    editing: bool,
) -> Option<&'static str> {
    if state.display_name.as_deref().unwrap_or("").trim().is_empty() {
        return Some("nameRequired");
    }
    if !editing {
        let id = state.id.trim();
        if id.is_empty() {
            return Some("idRequired");
        }
        if !provider_id_valid(id) {
            return Some("idInvalid");
        }
    }
    if require_api_key && state.api_key.trim().is_empty() {
        return Some("apiKeyRequired");
    }
    if !state.api_key.trim().is_empty() && !state.api_key_env.as_deref().unwrap_or("").trim().is_empty() {
        return Some("credentialConflict");
    }
    if require_base_url && state.base_url.trim().is_empty() {
        return Some("baseUrlRequired");
    }
    if state.models.is_empty() {
        return Some("modelRequired");
    }
    for row in &state.models {
        if row.model.trim().is_empty() {
            return Some("modelRequired");
        }
        let size = row.max_context_size.trim();
        if size.is_empty() {
            return Some("contextSizeRequired");
        }
        if !size.chars().all(|c| c.is_ascii_digit()) || size.parse::<f64>().map(|n| n < 1.0).unwrap_or(true) {
            return Some("contextSizeInvalid");
        }
    }
    let default_model = state.default_model.as_deref().unwrap_or("").trim();
    if !default_model.is_empty() && !state.models.iter().any(|r| r.model.trim() == default_model) {
        return Some("defaultModelUnknown");
    }
    None
}

fn build_models(rows: &[ModelRow]) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            let display_name = row.display_name.trim();
            let mut obj = Map::new();
            obj.insert("model".into(), json!(row.model.trim()));
            obj.insert("maxContextSize".into(), json!(row.max_context_size.trim().parse::<f64>().unwrap_or(0.0)));
            if !row.capabilities.is_empty() {
                obj.insert("capabilities".into(), json!(row.capabilities));
            }
            if !row.support_efforts.is_empty() {
                obj.insert("supportEfforts".into(), json!(row.support_efforts));
            }
            if let Some(v) = row.adaptive_thinking {
                obj.insert("adaptiveThinking".into(), json!(v));
            }
            if let Some(v) = &row.protocol {
                obj.insert("protocol".into(), json!(v));
            }
            obj.insert("baseUrl".into(), json!(row.base_url.trim()));
            if let Some(v) = row.max_input_size {
                obj.insert("maxInputSize".into(), json!(v));
            }
            if let Some(v) = row.max_output_size {
                obj.insert("maxOutputSize".into(), json!(v));
            }
            if let Some(v) = &row.default_effort {
                obj.insert("defaultEffort".into(), json!(v));
            }
            if let Some(v) = &row.off_effort {
                obj.insert("offEffort".into(), json!(v));
            }
            if !display_name.is_empty() {
                obj.insert("displayName".into(), json!(display_name));
            }
            Value::Object(obj)
        })
        .collect()
}

fn opt_trimmed(s: &Option<String>) -> String {
    s.as_deref().unwrap_or("").trim().to_string()
}

pub fn buildAddProviderInput(state: &ProviderFormState) -> Value {
    let id = state.id.trim().to_string();
    let display_name = opt_trimmed(&state.display_name);
    let api_key = state.api_key.trim().to_string();
    let api_key_env = opt_trimmed(&state.api_key_env);
    let custom_headers = parseKeyValueLines(state.custom_headers.as_deref());
    let env = parseKeyValueLines(state.env.as_deref());
    let base_url = state.base_url.trim().to_string();
    let default_model = opt_trimmed(&state.default_model);
    let mut obj = Map::new();
    obj.insert("id".into(), json!(id));
    if !display_name.is_empty() && display_name != id {
        obj.insert("displayName".into(), json!(display_name));
    }
    obj.insert("type".into(), json!(state.provider_type));
    obj.insert("models".into(), Value::Array(build_models(&state.models)));
    if !api_key.is_empty() {
        obj.insert("apiKey".into(), json!(api_key));
    }
    if !api_key_env.is_empty() {
        obj.insert("apiKeyEnv".into(), json!(api_key_env));
    }
    if let Some(h) = custom_headers {
        obj.insert("customHeaders".into(), Value::Object(h));
    }
    if let Some(e) = env {
        obj.insert("env".into(), Value::Object(e));
    }
    if !base_url.is_empty() {
        obj.insert("baseUrl".into(), json!(base_url));
    }
    if !default_model.is_empty() {
        obj.insert("defaultModel".into(), json!(default_model));
    }
    Value::Object(obj)
}

pub fn buildUpdateProviderInput(
    state: &ProviderFormState,
    existing: Option<&Value>,
    include_blank_api_key: bool,
    existing_default_model: Option<&str>,
) -> Value {
    let models = build_models(&state.models);
    let display_name = opt_trimmed(&state.display_name);
    let api_key = state.api_key.trim().to_string();
    let api_key_env = opt_trimmed(&state.api_key_env);
    let custom_headers = parseKeyValueLines(state.custom_headers.as_deref());
    let env = parseKeyValueLines(state.env.as_deref());
    let base_url = state.base_url.trim().to_string();
    let configured_default = existing_default_model.unwrap_or("").trim();
    let bare_default = match configured_default.find('/') {
        Some(idx) => &configured_default[idx + 1..],
        None => configured_default,
    };
    let default_model = opt_trimmed(&state.default_model);
    let mut obj = Map::new();
    if let Some(existing) = existing {
        if !display_name.is_empty() {
            let existing_id = existing.get("id").and_then(Value::as_str).unwrap_or("");
            obj.insert(
                "displayName".into(),
                json!(if display_name == existing_id { String::new() } else { display_name.clone() }),
            );
        }
    }
    obj.insert("type".into(), json!(state.provider_type));
    obj.insert("models".into(), Value::Array(models));
    if !(api_key.is_empty() && !include_blank_api_key) {
        obj.insert("apiKey".into(), json!(api_key));
    }
    if !api_key_env.is_empty() {
        obj.insert("apiKeyEnv".into(), json!(api_key_env));
    }
    let existing_nonempty = |field: &str| -> bool {
        existing
            .and_then(|e| e.get(field))
            .and_then(Value::as_object)
            .map(|m| !m.is_empty())
            .unwrap_or(false)
    };
    if let Some(h) = custom_headers {
        obj.insert("customHeaders".into(), Value::Object(h));
    } else if existing.is_some() && existing_nonempty("customHeaders") {
        obj.insert("customHeaders".into(), Value::Object(Map::new()));
    }
    if let Some(e) = env {
        obj.insert("env".into(), Value::Object(e));
    } else if existing.is_some() && existing_nonempty("env") {
        obj.insert("env".into(), Value::Object(Map::new()));
    }
    if !base_url.is_empty() {
        obj.insert("baseUrl".into(), json!(base_url));
    }
    if !default_model.is_empty() {
        obj.insert("defaultModel".into(), json!(default_model));
    } else if !bare_default.is_empty() {
        obj.insert("defaultModel".into(), Value::Null);
    }
    Value::Object(obj)
}

pub fn isManagedOAuthProvider(provider: &Value) -> bool {
    provider.get("id").and_then(Value::as_str) == Some(MANAGED_KIMI_CODE_PROVIDER_ID)
        && provider.get("type").and_then(Value::as_str) == Some("kimi")
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use super::*;
    use std::collections::HashSet;

    #[core::prelude::v1::test]
    fn builds_ids_and_validates_forms() {
        let taken: HashSet<String> = ["provider".to_string(), "provider-2".to_string()].into();
        assert_eq!(providerIdFromName("  --My Provider! ", &HashSet::new()), "My Provider");
        assert_eq!(providerIdFromName("未知", &HashSet::new()), "未知");
        assert_eq!(providerIdFromName("!!!", &taken), "provider-3");
        assert_eq!(providerIdFromName("", &taken), "");

        let mut state = ProviderFormState {
            id: "p1".into(),
            display_name: Some("P1".into()),
            provider_type: "openai".into(),
            api_key: "k".into(),
            base_url: "https://x".into(),
            models: vec![ModelRow {
                model: "m".into(),
                max_context_size: "100".into(),
                display_name: "M".into(),
                ..ModelRow::default()
            }],
            ..ProviderFormState::default()
        };
        assert_eq!(validateProviderForm(&state, true, true, false), None);
        state.id = "bad id!".into();
        assert_eq!(validateProviderForm(&state, true, true, false), Some("idInvalid"));
        state.id = "p1".into();
        state.api_key_env = Some("ENV".into());
        assert_eq!(validateProviderForm(&state, true, true, false), Some("credentialConflict"));
    }

    #[core::prelude::v1::test]
    fn builds_provider_payloads() {
        let state = ProviderFormState {
            id: "p1".into(),
            display_name: Some("p1".into()),
            provider_type: "anthropic".into(),
            api_key: "secret".into(),
            custom_headers: Some("X-A=1\nX-B = 2".into()),
            base_url: "https://api.test".into(),
            models: vec![emptyModelRow()],
            ..ProviderFormState::default()
        };
        let add = buildAddProviderInput(&state);
        assert_eq!(add["id"], "p1");
        assert!(add.get("displayName").is_none());
        assert_eq!(add["customHeaders"]["X-A"], "1");
        assert_eq!(adaptBaseUrlForType("https://x/v1/", "anthropic"), "https://x");
        assert_eq!(adaptBaseUrlForType("https://x/v1", "openai"), "https://x/v1");
        let existing = json!({"id": "p1", "env": {"A": "B"}});
        let upd = buildUpdateProviderInput(&state, Some(&existing), false, Some("m"));
        assert_eq!(upd["defaultModel"], serde_json::Value::Null);
        assert_eq!(upd["env"], json!({}));
    }
}