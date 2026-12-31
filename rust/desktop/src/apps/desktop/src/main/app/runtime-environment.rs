//! Port of `apps/desktop/src/main/app/runtime-environment.ts` (410 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::Map;

use crate::apps::desktop::src::main::app::atomic_json::write_atomic_json_sync;
use crate::apps::desktop::src::main::release::release_channel::release_channel_name;
use crate::apps::desktop::src::shared::runtime_environment::{
    is_runtime_environment_key, normalize_portable_home_syntax, RuntimeEnvironmentOverrides,
    RuntimeEnvironmentState, RuntimeEnvironmentValidationCode, RUNTIME_ENVIRONMENT_KEYS,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/app/runtime-environment.ts";
pub const TS_LINES: usize = 410;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PersistedRuntimeEnvironment", "interface"),
    ("RuntimeEnvironmentValidationError", "class"),
    ("runtimeEnvironmentCustomizationEnabled", "function"),
    ("runtimeEnvironmentFilePath", "function"),
    ("expandRuntimeHome", "function"),
    ("resolveRuntimeEnvironmentOverrides", "function"),
    ("normalizeOverridesObject", "function"),
    ("parsePersistedRuntimeEnvironment", "function"),
    ("parseRuntimeEnvironmentInput", "function"),
    ("areRuntimeEnvironmentOverridesEqual", "function"),
    ("readRuntimeEnvironment", "function"),
    ("writeRuntimeEnvironment", "function"),
    ("restoreRuntimeEnvironmentForRelaunch", "function"),
    ("applyRuntimeEnvironmentOverrides", "function"),
    ("logRuntimeEnvironmentBootIssue", "function"),
    ("getRuntimeEnvironmentState", "function"),
];

pub const ORIGINAL_ENV_KEY: &str = "KIMI_DESKTOP_ORIGINAL_ENV";

pub const RUNTIME_ENV_KEYS: [&str; 4] = RUNTIME_ENVIRONMENT_KEYS;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersistedRuntimeEnvironment {
    pub enabled: bool,
    pub overrides: RuntimeEnvironmentOverrides,
}

impl PersistedRuntimeEnvironment {
    pub fn to_value(&self) -> Value {
        let mut overrides_map = Map::new();
        for (k, v) in &self.overrides {
            overrides_map.insert(k.clone(), Value::String(v.clone()));
        }
        json!({
            "enabled": self.enabled,
            "overrides": Value::Object(overrides_map),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeEnvironmentValidationError {
    pub code: RuntimeEnvironmentValidationCode,
    pub message: String,
    pub field: Option<String>,
}

impl RuntimeEnvironmentValidationError {
    pub fn new(
        code: RuntimeEnvironmentValidationCode,
        message: impl Into<String>,
        field: Option<impl Into<String>>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            field: field.map(Into::into),
        }
    }
}

impl std::fmt::Display for RuntimeEnvironmentValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RuntimeEnvironmentValidationError {}

#[derive(Default)]
struct AppliedRuntimeState {
    applied_enabled: bool,
    applied_overrides: RuntimeEnvironmentOverrides,
    boot_load_error: Option<String>,
}

fn applied_state() -> &'static Mutex<AppliedRuntimeState> {
    static STATE: OnceLock<Mutex<AppliedRuntimeState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(AppliedRuntimeState::default()))
}

pub fn runtime_environment_customization_enabled(version: &str, is_packaged: bool) -> bool {
    release_channel_name(version, is_packaged) != "stable"
}

pub fn runtime_environment_file_path(user_data_dir: &Path) -> PathBuf {
    user_data_dir.join("runtime-environment.json")
}

fn is_plain_object(value: &Value) -> bool {
    value.is_object()
}

fn normalize_endpoint(
    value: &str,
    field: &str,
) -> Result<String, RuntimeEnvironmentValidationError> {
    normalize_endpoint_checked(value, field)
}

fn normalize_portable_home(value: &str) -> Result<String, RuntimeEnvironmentValidationError> {
    normalize_portable_home_checked(value)
}

pub fn capture_original_runtime_environment() -> BTreeMap<String, Option<String>> {
    ensure_original_env_snapshot()
}

pub fn get_runtime_environment_state(
    version: &str,
    is_packaged: bool,
    user_data_dir: &Path,
) -> RuntimeEnvironmentState {
    get_runtime_environment_state_for(version, is_packaged, user_data_dir)
}

fn normalize_endpoint_checked(
    value: &str,
    field: &str,
) -> Result<String, RuntimeEnvironmentValidationError> {
    let parsed = url::Url::parse(value).map_err(|_| {
        RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidUrl,
            format!("Invalid URL for {field}"),
            Some(field),
        )
    })?;
    if (parsed.scheme() != "http" && parsed.scheme() != "https")
        || !parsed.has_host()
        || value.contains('\0')
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidUrl,
            format!("Invalid URL for {field}"),
            Some(field),
        ));
    }
    Ok(value.to_string())
}

fn normalize_portable_home_checked(value: &str) -> Result<String, RuntimeEnvironmentValidationError> {
    if value.contains('\0') {
        return Err(RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidHome,
            "Invalid path for KIMI_CODE_HOME",
            Some("KIMI_CODE_HOME"),
        ));
    }
    if let Some(portable) = normalize_portable_home_syntax(value) {
        return Ok(portable);
    }
    if !Path::new(value).is_absolute() {
        return Err(RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidHome,
            "Invalid path for KIMI_CODE_HOME",
            Some("KIMI_CODE_HOME"),
        ));
    }
    Ok(value.to_string())
}

pub fn expand_runtime_home(stored: &str, home_dir: &str) -> String {
    let base = PathBuf::from(home_dir);
    if stored == "~" {
        return base.to_string_lossy().to_string();
    }
    if let Some(rest) = stored
        .strip_prefix("~/")
        .or_else(|| stored.strip_prefix("~\\"))
    {
        return base.join(rest).to_string_lossy().to_string();
    }
    PathBuf::from(stored).to_string_lossy().to_string()
}

pub fn resolve_runtime_environment_overrides(
    overrides: &RuntimeEnvironmentOverrides,
    home_dir: &str,
) -> RuntimeEnvironmentOverrides {
    let mut resolved = BTreeMap::new();
    for key in RUNTIME_ENVIRONMENT_KEYS {
        let Some(value) = overrides.get(key) else {
            continue;
        };
        let next = if key == "KIMI_CODE_HOME" {
            expand_runtime_home(value, home_dir)
        } else {
            value.clone()
        };
        resolved.insert(key.to_string(), next);
    }
    resolved
}

pub fn normalize_overrides_object(
    value: &Value,
    require_non_empty: bool,
) -> Result<RuntimeEnvironmentOverrides, RuntimeEnvironmentValidationError> {
    let Some(obj) = value.as_object() else {
        return Err(RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidShape,
            "Runtime environment configuration must be a JSON object",
            None::<&str>,
        ));
    };
    let mut overrides = BTreeMap::new();
    for (key, raw_item) in obj {
        if !is_runtime_environment_key(key) {
            return Err(RuntimeEnvironmentValidationError::new(
                RuntimeEnvironmentValidationCode::UnknownKey,
                format!("Unknown key \"{key}\""),
                Some(key.as_str()),
            ));
        }
        if raw_item.is_null() {
            continue;
        }
        let Some(raw_str) = raw_item.as_str() else {
            let code = if key == "KIMI_CODE_HOME" {
                RuntimeEnvironmentValidationCode::InvalidHome
            } else {
                RuntimeEnvironmentValidationCode::InvalidUrl
            };
            return Err(RuntimeEnvironmentValidationError::new(
                code,
                format!("Expected string value for {key}"),
                Some(key.as_str()),
            ));
        };
        let trimmed = raw_str.trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = if key == "KIMI_CODE_HOME" {
            normalize_portable_home_checked(trimmed)?
        } else {
            normalize_endpoint_checked(trimmed, key)?
        };
        overrides.insert(key.clone(), normalized);
    }
    if require_non_empty && overrides.is_empty() {
        return Err(RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::EmptyOverrides,
            "Configure at least one environment variable",
            None::<&str>,
        ));
    }
    Ok(overrides)
}

pub fn parse_persisted_runtime_environment(
    value: &Value,
) -> Result<PersistedRuntimeEnvironment, RuntimeEnvironmentValidationError> {
    let Some(obj) = value.as_object() else {
        return Err(RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidShape,
            "Runtime environment configuration must be a JSON object",
            None::<&str>,
        ));
    };
    if obj.is_empty() {
        return Ok(PersistedRuntimeEnvironment {
            enabled: false,
            overrides: BTreeMap::new(),
        });
    }
    if obj.contains_key("enabled") || obj.contains_key("overrides") {
        for key in obj.keys() {
            if key != "enabled" && key != "overrides" {
                return Err(RuntimeEnvironmentValidationError::new(
                    RuntimeEnvironmentValidationCode::UnknownKey,
                    format!("Unknown key \"{key}\""),
                    Some(key.as_str()),
                ));
            }
        }
        let enabled = match obj.get("enabled") {
            None => true,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(RuntimeEnvironmentValidationError::new(
                    RuntimeEnvironmentValidationCode::InvalidShape,
                    "\"enabled\" must be a boolean",
                    None::<&str>,
                ));
            }
        };
        let overrides = match obj.get("overrides") {
            None => BTreeMap::new(),
            Some(ov) => normalize_overrides_object(ov, enabled)?,
        };
        if enabled && overrides.is_empty() {
            return Err(RuntimeEnvironmentValidationError::new(
                RuntimeEnvironmentValidationCode::EmptyOverrides,
                "Configure at least one environment variable",
                None::<&str>,
            ));
        }
        return Ok(PersistedRuntimeEnvironment { enabled, overrides });
    }
    let overrides = normalize_overrides_object(value, false)?;
    Ok(PersistedRuntimeEnvironment {
        enabled: !overrides.is_empty(),
        overrides,
    })
}

pub fn parse_runtime_environment_input(
    enabled: bool,
    raw_json: &str,
) -> Result<PersistedRuntimeEnvironment, RuntimeEnvironmentValidationError> {
    let cleaned = raw_json.trim_start_matches('\u{FEFF}').trim();
    if cleaned.is_empty() {
        if enabled {
            return Err(RuntimeEnvironmentValidationError::new(
                RuntimeEnvironmentValidationCode::EmptyOverrides,
                "Configure at least one environment variable",
                None::<&str>,
            ));
        }
        return Ok(PersistedRuntimeEnvironment {
            enabled: false,
            overrides: BTreeMap::new(),
        });
    }
    let parsed: Value = serde_json::from_str(cleaned).map_err(|err| {
        RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidJson,
            err.to_string(),
            None::<&str>,
        )
    })?;
    if let Some(obj) = parsed.as_object() {
        if obj.contains_key("overrides")
            && obj.keys().all(|k| k == "enabled" || k == "overrides")
        {
            return Ok(PersistedRuntimeEnvironment {
                enabled,
                overrides: normalize_overrides_object(obj.get("overrides").unwrap(), enabled)?,
            });
        }
    }
    Ok(PersistedRuntimeEnvironment {
        enabled,
        overrides: normalize_overrides_object(&parsed, enabled)?,
    })
}

pub fn are_runtime_environment_overrides_equal(
    left: &RuntimeEnvironmentOverrides,
    right: &RuntimeEnvironmentOverrides,
) -> bool {
    RUNTIME_ENVIRONMENT_KEYS
        .iter()
        .all(|key| left.get(*key) == right.get(*key))
}

pub fn read_runtime_environment(
    user_data_dir: &Path,
) -> Result<PersistedRuntimeEnvironment, RuntimeEnvironmentValidationError> {
    read_runtime_environment_at_path(&runtime_environment_file_path(user_data_dir))
}

fn read_runtime_environment_at_path(path: &Path) -> Result<PersistedRuntimeEnvironment, RuntimeEnvironmentValidationError> {
    let raw = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PersistedRuntimeEnvironment {
                enabled: false,
                overrides: BTreeMap::new(),
            });
        }
        Err(err) => {
            return Err(RuntimeEnvironmentValidationError::new(
                RuntimeEnvironmentValidationCode::InvalidShape,
                err.to_string(),
                None::<&str>,
            ));
        }
    };
    let cleaned = raw.trim_start_matches('\u{FEFF}');
    let parsed: Value = serde_json::from_str(cleaned).map_err(|err| {
        RuntimeEnvironmentValidationError::new(
            RuntimeEnvironmentValidationCode::InvalidJson,
            err.to_string(),
            None::<&str>,
        )
    })?;
    parse_persisted_runtime_environment(&parsed)
}

pub fn write_runtime_environment(
    input: &PersistedRuntimeEnvironment,
    user_data_dir: &Path,
) -> Result<PersistedRuntimeEnvironment, String> {
    let normalized = parse_persisted_runtime_environment(&input.to_value())
        .map_err(|err| err.to_string())?;
    let path = runtime_environment_file_path(user_data_dir);
    write_atomic_json_sync(&path, &normalized.to_value()).map_err(|err| err.to_string())?;
    if let Ok(mut st) = applied_state().lock() {
        st.boot_load_error = None;
    }
    Ok(normalized)
}

fn read_stored_original_env() -> Option<BTreeMap<String, Option<String>>> {
    let raw = std::env::var(ORIGINAL_ENV_KEY).ok()?;
    if raw.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let obj = parsed.as_object()?;
    let mut snapshot = BTreeMap::new();
    for key in RUNTIME_ENVIRONMENT_KEYS {
        let item = obj.get(key)?;
        if item.is_null() {
            snapshot.insert(key.to_string(), None);
        } else if let Some(s) = item.as_str() {
            snapshot.insert(key.to_string(), Some(s.to_string()));
        } else {
            return None;
        }
    }
    Some(snapshot)
}

fn ensure_original_env_snapshot() -> BTreeMap<String, Option<String>> {
    if let Some(existing) = read_stored_original_env() {
        return existing;
    }
    let mut snapshot = BTreeMap::new();
    let mut json_map = Map::new();
    for key in RUNTIME_ENVIRONMENT_KEYS {
        let val = std::env::var(key).ok();
        match &val {
            Some(s) => {
                json_map.insert(key.to_string(), Value::String(s.clone()));
            }
            None => {
                json_map.insert(key.to_string(), Value::Null);
            }
        }
        snapshot.insert(key.to_string(), val);
    }
    if let Ok(encoded) = serde_json::to_string(&Value::Object(json_map)) {
        std::env::set_var(ORIGINAL_ENV_KEY, encoded);
    }
    snapshot
}

fn restore_env_from_snapshot(snapshot: &BTreeMap<String, Option<String>>) {
    for key in RUNTIME_ENVIRONMENT_KEYS {
        match snapshot.get(key).and_then(|v| v.as_deref()) {
            Some(original) => std::env::set_var(key, original),
            None => std::env::remove_var(key),
        }
    }
}

pub fn restore_runtime_environment_for_relaunch() {
    if let Some(snapshot) = read_stored_original_env() {
        restore_env_from_snapshot(&snapshot);
    }
}

pub fn apply_runtime_environment_overrides_for(
    version: &str,
    is_packaged: bool,
    user_data_dir: &Path,
    home_dir: &str,
) {
    apply_runtime_environment_at_path(version, is_packaged, &runtime_environment_file_path(user_data_dir), home_dir);
}

fn apply_runtime_environment_at_path(version: &str, is_packaged: bool, path: &Path, home_dir: &str) {
    static APPLY: Mutex<()> = Mutex::new(());
    let _operation = APPLY.lock().unwrap_or_else(|error| error.into_inner());
    let original = ensure_original_env_snapshot();
    restore_env_from_snapshot(&original);
    if !runtime_environment_customization_enabled(version, is_packaged) {
        *applied_state().lock().unwrap_or_else(|error| error.into_inner()) = AppliedRuntimeState::default();
        return;
    }
    let persisted = match read_runtime_environment_at_path(path) {
        Ok(p) => p,
        Err(err) => {
            if let Ok(mut st) = applied_state().lock() {
                st.applied_enabled = false;
                st.applied_overrides.clear();
                st.boot_load_error = Some(err.to_string());
            }
            return;
        }
    };
    if persisted.enabled && persisted.overrides.get("KIMI_CODE_HOME").is_some_and(|home| normalize_portable_home_syntax(home).is_some()) && !Path::new(home_dir).is_absolute() {
        *applied_state().lock().unwrap_or_else(|error| error.into_inner()) = AppliedRuntimeState { applied_enabled: false, applied_overrides: BTreeMap::new(), boot_load_error: Some("Desktop home directory is unavailable for portable KIMI_CODE_HOME".into()) };
        return;
    }
    let resolved = if persisted.enabled {
        resolve_runtime_environment_overrides(&persisted.overrides, home_dir)
    } else {
        BTreeMap::new()
    };
    for key in RUNTIME_ENVIRONMENT_KEYS {
        if let Some(value) = resolved.get(key) {
            std::env::set_var(key, value);
        }
    }
    *applied_state().lock().unwrap_or_else(|error| error.into_inner()) = AppliedRuntimeState {
        applied_enabled: persisted.enabled, applied_overrides: resolved, boot_load_error: None,
    };
}

pub fn native_applied_runtime_environment() -> Value {
    let state = applied_state().lock().unwrap_or_else(|error| error.into_inner());
    json!({"enabled":state.applied_enabled,"overrides":state.applied_overrides,"loadError":state.boot_load_error})
}

pub fn inherit_native_applied_runtime_environment(value: &Value) -> Result<(), String> {
    let enabled = value.get("enabled").and_then(Value::as_bool).ok_or("Missing applied runtime environment enabled state")?;
    let overrides = normalize_overrides_object(value.get("overrides").ok_or("Missing applied runtime environment overrides")?, enabled).map_err(|error| error.to_string())?;
    if !enabled && !overrides.is_empty() { return Err("Disabled applied runtime environment contains overrides".into()); }
    for (key, value) in &overrides {
        if std::env::var(key).as_deref() != Ok(value.as_str()) { return Err(format!("Applied runtime environment does not match inherited {key}")); }
    }
    let load_error = match value.get("loadError") { None | Some(Value::Null) => None, Some(Value::String(error)) => Some(error.clone()), _ => return Err("Invalid runtime environment boot error".into()) };
    *applied_state().lock().map_err(|_| "Applied runtime environment state poisoned")? = AppliedRuntimeState { applied_enabled: enabled, applied_overrides: overrides, boot_load_error: load_error };
    Ok(())
}

pub fn log_runtime_environment_boot_issue(mut log_error: impl FnMut(&str)) {
    let err = applied_state()
        .lock()
        .ok()
        .and_then(|st| st.boot_load_error.clone());
    if let Some(message) = err {
        log_error(&format!(
            "[kimi-desktop] failed to load runtime environment config: {message}"
        ));
    }
}

pub fn get_runtime_environment_state_for(
    version: &str,
    is_packaged: bool,
    user_data_dir: &Path,
) -> RuntimeEnvironmentState {
    if !runtime_environment_customization_enabled(version, is_packaged) {
        return RuntimeEnvironmentState::default();
    }
    let (applied_enabled, applied_overrides, boot_load_error) = applied_state()
        .lock()
        .map(|st| {
            (
                st.applied_enabled,
                st.applied_overrides.clone(),
                st.boot_load_error.clone(),
            )
        })
        .unwrap_or_default();
    match read_runtime_environment(user_data_dir) {
        Ok(persisted) => RuntimeEnvironmentState {
            available: true,
            enabled: persisted.enabled,
            overrides: persisted.overrides,
            applied_enabled,
            applied_overrides,
            load_error: boot_load_error,
            raw_json: None,
        },
        Err(err) => {
            let raw_json = std::fs::read_to_string(runtime_environment_file_path(user_data_dir)).ok();
            RuntimeEnvironmentState {
                available: true,
                enabled: applied_enabled,
                overrides: BTreeMap::new(),
                applied_enabled,
                applied_overrides,
                load_error: boot_load_error.or_else(|| Some(err.to_string())),
                raw_json,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Existing desktop runtime-environment helpers (preserved for current callers)
// ---------------------------------------------------------------------------

/// Returns Err(field) on validation failure.
pub fn normalize_runtime_overrides(input: &Value, require_endpoints: bool) -> Result<Value, String> {
    let overrides = normalize_overrides_object(input, false).map_err(|error| error.field.unwrap_or_default())?;
    if require_endpoints {
        for key in RUNTIME_ENV_KEYS.into_iter().filter(|key| *key != "KIMI_CODE_HOME") {
            if !overrides.contains_key(key) { return Err(key.to_string()); }
        }
    }
    Ok(json!(resolve_runtime_environment_overrides(&overrides, &runtime_user_home())))
}

pub fn read_runtime_environment_overrides() -> Value {
    match read_runtime_environment_at_path(&runtime_environment_path()) {
        Ok(persisted) => json!(persisted.overrides),
        Err(error) => { crate::diagnostics::log::warn(&format!("Runtime environment configuration read failed: {error}")); json!({}) },
    }
}

pub fn write_runtime_environment_overrides(overrides: &Value) -> std::io::Result<()> {
    let normalized = parse_persisted_runtime_environment(overrides).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    write_atomic_json_sync(&runtime_environment_path(), &normalized.to_value())
}

pub fn apply_runtime_environment_overrides() {
    apply_runtime_environment_overrides_from_path(&runtime_environment_path());
}

pub fn apply_runtime_environment_overrides_from_path(path: &Path) {
    let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
    let home = runtime_user_home();
    apply_runtime_environment_at_path(&version, packaged, path, &home);
}

pub fn restore_inherited_runtime_env() {
    restore_env_from_snapshot(&ensure_original_env_snapshot());
}

fn runtime_user_home() -> String {
    std::env::var("USERPROFILE").ok().filter(|home| !home.is_empty()).or_else(|| std::env::var("HOME").ok()).unwrap_or_default()
}

pub fn relaunch_self() {
    relaunch_native_with_args(&std::env::args().skip(1).collect::<Vec<_>>());
}

pub fn relaunch_native_with_args(args: &[String]) {
    match crate::release::pr_preview_launcher::request_environment_restart(args) {
        Ok(()) => { mark_quit_started(); mark_clean_exit(); }
        Err(error) => crate::diagnostics::log::warn(&format!("[native-relaunch] {error}")),
    }
}

pub fn runtime_environment_path() -> PathBuf {
    if let Some(path) = crate::release::pr_preview_launcher::child_session().and_then(|session| session["runtimeEnvironmentPath"].as_str()).filter(|path| Path::new(path).is_absolute()) {
        return PathBuf::from(path);
    }
    static ORIGINAL_PATH: OnceLock<PathBuf> = OnceLock::new();
    ORIGINAL_PATH.get_or_init(|| match electron_ui_state_path() {
        Some(state_path) => state_path
            .parent()
            .map(|dir| dir.join("runtime-environment.json"))
            .unwrap_or_else(|| default_kimi_home().join("runtime-environment.json")),
        None => default_kimi_home().join("runtime-environment.json"),
    }).clone()
}

pub fn inherited_runtime_env() -> &'static Vec<(String, Option<String>)> {
    static INHERITED: OnceLock<Vec<(String, Option<String>)>> = OnceLock::new();
    INHERITED.get_or_init(|| ensure_original_env_snapshot().into_iter().collect())
}

pub fn normalize_runtime_endpoint(value: &str) -> bool {
    normalize_endpoint_checked(value, "KIMI_CODE_BASE_URL").is_ok()
}

pub fn normalize_runtime_home(value: &str) -> Option<String> {
    normalize_portable_home_checked(value).ok().map(|value| expand_runtime_home(&value, &runtime_user_home()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_overrides_and_accepts_null() {
        let normalized = normalize_overrides_object(
            &json!({
                "KIMI_CODE_HOME": "%USERPROFILE%\\custom",
                "KIMI_CODE_BASE_URL": "https://api.example.com",
                "KIMI_CODE_OAUTH_HOST": null,
                "KIMI_CODE_REMOTE_CONTROL_RELAY_URL": "  "
            }),
            true,
        )
        .unwrap();
        assert_eq!(normalized.get("KIMI_CODE_HOME").map(String::as_str), Some("~/custom"));
        assert_eq!(
            normalized.get("KIMI_CODE_BASE_URL").map(String::as_str),
            Some("https://api.example.com")
        );
        assert!(!normalized.contains_key("KIMI_CODE_OAUTH_HOST"));

        let err = normalize_overrides_object(&json!({}), true).unwrap_err();
        assert_eq!(err.code, RuntimeEnvironmentValidationCode::EmptyOverrides);

        let err = normalize_overrides_object(&json!({ "UNKNOWN": "x" }), false).unwrap_err();
        assert_eq!(err.code, RuntimeEnvironmentValidationCode::UnknownKey);
        assert_eq!(err.field.as_deref(), Some("UNKNOWN"));

        let err = normalize_overrides_object(
            &json!({ "KIMI_CODE_BASE_URL": "not-a-valid-url" }),
            false,
        )
        .unwrap_err();
        assert_eq!(err.code, RuntimeEnvironmentValidationCode::InvalidUrl);
    }

    #[core::prelude::v1::test]
    fn parses_persisted_and_raw_input_with_bom() {
        let parsed = parse_runtime_environment_input(
            true,
            "\u{FEFF}{\"enabled\": false, \"overrides\": {\"KIMI_CODE_BASE_URL\": \"https://a.example\"}}",
        )
        .unwrap();
        assert!(parsed.enabled);
        assert_eq!(
            parsed.overrides.get("KIMI_CODE_BASE_URL").map(String::as_str),
            Some("https://a.example")
        );

        let disabled = parse_runtime_environment_input(false, "").unwrap();
        assert!(!disabled.enabled);
        assert!(disabled.overrides.is_empty());

        let legacy = parse_persisted_runtime_environment(&json!({
            "KIMI_CODE_BASE_URL": "https://legacy.example"
        }))
        .unwrap();
        assert!(legacy.enabled);
        assert!(are_runtime_environment_overrides_equal(&legacy.overrides, &legacy.overrides));

        let bad_enabled = parse_persisted_runtime_environment(&json!({ "enabled": "yes" })).unwrap_err();
        assert_eq!(bad_enabled.code, RuntimeEnvironmentValidationCode::InvalidShape);
    }

    #[core::prelude::v1::test]
    fn native_runtime_file_uses_strict_persisted_wrapper_and_portable_home() {
        let root = std::env::temp_dir().join(format!("kimi-native-runtime-{}", crate::prelude::uuid_v4_string()));
        std::fs::create_dir_all(&root).unwrap();
        let path = runtime_environment_file_path(&root);
        std::fs::write(&path, "\u{feff}{\"enabled\":false,\"overrides\":{\"KIMI_CODE_HOME\":\"$HOME/custom\",\"KIMI_CODE_BASE_URL\":\" https://api.example.test \"}}").unwrap();
        let parsed = read_runtime_environment_at_path(&path).unwrap();
        assert!(!parsed.enabled);
        assert_eq!(parsed.overrides.get("KIMI_CODE_HOME").map(String::as_str), Some("~/custom"));
        write_runtime_environment(&parsed, &root).unwrap();
        assert_eq!(read_runtime_environment(&root).unwrap(), parsed);
        for malformed in [json!({"enabled":true,"overrides":{}}), json!({"enabled":"yes","overrides":{}}), json!({"enabled":false,"unknown":true}), json!({"KIMI_CODE_BASE_URL":"https://api.example.test/\0"})] {
            std::fs::write(&path, malformed.to_string()).unwrap();
            assert!(read_runtime_environment(&root).is_err());
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&root).unwrap();
    }

    #[core::prelude::v1::test]
    fn native_applied_runtime_environment_rejects_unknown_or_unapplied_values() {
        assert!(inherit_native_applied_runtime_environment(&json!({"enabled":false,"overrides":{"KIMI_CODE_BASE_URL":"https://api.example.test"}})).is_err());
        assert!(inherit_native_applied_runtime_environment(&json!({"enabled":true,"overrides":{"UNKNOWN":"value"}})).is_err());
        assert!(inherit_native_applied_runtime_environment(&json!({"enabled":true,"overrides":{"KIMI_CODE_BASE_URL":"not a URL"}})).is_err());
        assert!(inherit_native_applied_runtime_environment(&json!({"enabled":false,"overrides":{},"loadError":42})).is_err());
    }

    #[core::prelude::v1::test]
    fn channel_guard_blocks_stable_packaged() {
        assert!(!runtime_environment_customization_enabled("1.7.0", true));
        assert!(runtime_environment_customization_enabled("1.7.0-canary.1", true));
        assert!(runtime_environment_customization_enabled("1.7.0-preview.1", true));
        assert!(runtime_environment_customization_enabled("1.7.0", false));
    }
}
