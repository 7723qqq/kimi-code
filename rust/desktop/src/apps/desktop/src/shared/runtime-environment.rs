// Port of apps/desktop/src/shared/runtime-environment.ts

use std::collections::BTreeMap;

pub const RUNTIME_ENVIRONMENT_KEYS: [&str; 4] = [
    "KIMI_CODE_HOME",
    "KIMI_CODE_OAUTH_HOST",
    "KIMI_CODE_BASE_URL",
    "KIMI_CODE_REMOTE_CONTROL_RELAY_URL",
];

pub type RuntimeEnvironmentKey = &'static str;
pub type RuntimeEnvironmentOverrides = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeEnvironmentState {
    pub available: bool,
    pub enabled: bool,
    pub overrides: RuntimeEnvironmentOverrides,
    pub applied_enabled: bool,
    pub applied_overrides: RuntimeEnvironmentOverrides,
    pub load_error: Option<String>,
    pub raw_json: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RuntimeEnvironmentSaveInput {
    pub enabled: bool,
    pub raw_json: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeEnvironmentValidationCode {
    InvalidJson,
    InvalidShape,
    EmptyOverrides,
    UnknownKey,
    InvalidHome,
    InvalidUrl,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuntimeEnvironmentSaveResult {
    Relaunching { state: RuntimeEnvironmentState },
    Saved { state: RuntimeEnvironmentState },
    Cancelled,
    Unavailable,
    Invalid { code: RuntimeEnvironmentValidationCode, message: String, field: Option<String> },
    Error { error: String },
}

pub fn is_runtime_environment_key(value: &str) -> bool {
    RUNTIME_ENVIRONMENT_KEYS.contains(&value)
}

pub fn normalize_portable_home_syntax(value: &str) -> Option<String> {
    if value == "~" || value == "$HOME" || value == "${HOME}" || value.eq_ignore_ascii_case("%USERPROFILE%") {
        return Some("~".into());
    }
    // regex: /^(?:~|\$HOME|\$\{HOME\}|%USERPROFILE%)([\\/].*)$/i
    let lower = value.to_lowercase();
    let prefixes = ["~", "$home", "${home}", "%userprofile%"];
    for p in prefixes {
        if lower.starts_with(p) {
            let rest = &value[p.len()..];
            if rest.is_empty() {
                return None; // handled above
            }
            let first = rest.chars().next().unwrap();
            if first == '/' || first == '\\' {
                let rest = rest[1..].replace('\\', "/");
                return Some(if rest.is_empty() { "~".into() } else { format!("~/{}", rest) });
            }
        }
    }
    None
}

pub fn as_runtime_environment_overrides(value: &serde_json::Value) -> Option<RuntimeEnvironmentOverrides> {
    let obj = value.as_object()?;
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        if !is_runtime_environment_key(k) { return None; }
        let s = v.as_str()?;
        out.insert(k.clone(), s.to_string());
    }
    Some(out)
}

pub fn as_runtime_environment_state(value: &serde_json::Value) -> Option<RuntimeEnvironmentState> {
    let obj = value.as_object()?;
    let available = obj.get("available")?.as_bool()?;
    let enabled = obj.get("enabled")?.as_bool()?;
    let applied_enabled = obj.get("appliedEnabled")?.as_bool()?;
    let overrides = as_runtime_environment_overrides(obj.get("overrides")?)?;
    let applied_overrides = as_runtime_environment_overrides(obj.get("appliedOverrides")?)?;
    Some(RuntimeEnvironmentState {
        available,
        enabled,
        overrides,
        applied_enabled,
        applied_overrides,
        load_error: obj.get("loadError").and_then(|v| v.as_str()).map(|s| s.to_string()),
        raw_json: obj.get("rawJson").and_then(|v| v.as_str()).map(|s| s.to_string()),
    })
}

pub fn as_runtime_environment_save_result(value: &serde_json::Value) -> Option<RuntimeEnvironmentSaveResult> {
    let obj = value.as_object()?;
    let status = obj.get("status")?.as_str()?;
    match status {
        "cancelled" => Some(RuntimeEnvironmentSaveResult::Cancelled),
        "unavailable" => Some(RuntimeEnvironmentSaveResult::Unavailable),
        "error" => {
            let err = obj.get("error")?.as_str()?;
            Some(RuntimeEnvironmentSaveResult::Error { error: err.to_string() })
        }
        "relaunching" | "saved" => {
            let state = as_runtime_environment_state(obj.get("state")?)?;
            if status == "relaunching" {
                Some(RuntimeEnvironmentSaveResult::Relaunching { state })
            } else {
                Some(RuntimeEnvironmentSaveResult::Saved { state })
            }
        }
        "invalid" => {
            let code_str = obj.get("code")?.as_str()?;
            let valid = ["invalid-json", "invalid-shape", "empty-overrides", "unknown-key", "invalid-home", "invalid-url"];
            if !valid.contains(&code_str) { return None; }
            let message = obj.get("message")?.as_str()?;
            let code = match code_str {
                "invalid-json" => RuntimeEnvironmentValidationCode::InvalidJson,
                "invalid-shape" => RuntimeEnvironmentValidationCode::InvalidShape,
                "empty-overrides" => RuntimeEnvironmentValidationCode::EmptyOverrides,
                "unknown-key" => RuntimeEnvironmentValidationCode::UnknownKey,
                "invalid-home" => RuntimeEnvironmentValidationCode::InvalidHome,
                "invalid-url" => RuntimeEnvironmentValidationCode::InvalidUrl,
                _ => return None,
            };
            let field = obj.get("field").and_then(|v| v.as_str()).map(|s| s.to_string());
            Some(RuntimeEnvironmentSaveResult::Invalid { code, message: message.to_string(), field })
        }
        _ => None,
    }
}
