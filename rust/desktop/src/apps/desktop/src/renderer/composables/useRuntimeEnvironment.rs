//! Port of `apps/desktop/src/renderer/composables/useRuntimeEnvironment.ts`.
//!
//! The TS controller wraps Vue refs around the runtime-environment bridge.
//! Rust keeps the pure draft parsing/formatting and the controller state
//! machine over an injectable bridge.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

use crate::apps::desktop::src::shared::runtime_environment::{
    is_runtime_environment_key, normalize_portable_home_syntax, RuntimeEnvironmentOverrides,
    RuntimeEnvironmentSaveInput, RuntimeEnvironmentSaveResult, RuntimeEnvironmentState,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useRuntimeEnvironment.ts";
pub const TS_LINES: usize = 170;

pub const TS_FUNCTIONS: &[&str] = &[
    "formatRuntimeEnvironmentOverrides",
    "parseDraftOverridesPreview",
    "createRuntimeEnvironmentController",
    "useRuntimeEnvironment",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RuntimeEnvironmentController", "interface"),
    ("formatRuntimeEnvironmentOverrides", "function"),
    ("parseDraftOverridesPreview", "function"),
    ("createRuntimeEnvironmentController", "function"),
    ("useRuntimeEnvironment", "function"),
];

fn has_bridge(available: bool) -> bool {
    available
}

pub fn create_runtime_environment_controller() -> RuntimeEnvironmentController {
    RuntimeEnvironmentController::new()
}

pub fn use_runtime_environment() -> RuntimeEnvironmentController {
    create_runtime_environment_controller()
}

fn is_plain_object(value: &Value) -> bool {
    value.is_object()
}

/// TS `formatRuntimeEnvironmentOverrides`: pretty JSON plus a trailing newline.
pub fn format_runtime_environment_overrides(overrides: &RuntimeEnvironmentOverrides) -> String {
    if overrides.is_empty() {
        return String::new();
    }
    let value = Value::Object(overrides.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect());
    format!("{}\n", serde_json::to_string_pretty(&value).unwrap_or_default())
}

/// TS `parseDraftOverridesPreview`: accepts a bare override map or an
/// `{ enabled, overrides }` wrapper, drops nulls/empties, normalizes the home
/// key, and returns null on any invalid key or value.
pub fn parse_draft_overrides_preview(raw_json: &str) -> Option<RuntimeEnvironmentOverrides> {
    let trimmed = raw_json.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Some(RuntimeEnvironmentOverrides::new());
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    if !is_plain_object(&parsed) {
        return None;
    }
    let parsed_obj = parsed.as_object()?;
    let wrapped = parsed_obj.contains_key("overrides")
        && parsed_obj.keys().all(|key| key == "enabled" || key == "overrides");
    let source = if wrapped { parsed_obj.get("overrides")? } else { &parsed };
    if !is_plain_object(source) {
        return None;
    }
    let mut result = RuntimeEnvironmentOverrides::new();
    for (key, item) in source.as_object()? {
        if !is_runtime_environment_key(key) {
            return None;
        }
        if item.is_null() {
            continue;
        }
        let text = item.as_str()?;
        let value = text.trim();
        if value.is_empty() {
            continue;
        }
        let normalized = if key == "KIMI_CODE_HOME" {
            normalize_portable_home_syntax(value).unwrap_or_else(|| value.to_string())
        } else {
            value.to_string()
        };
        result.insert(key.clone(), normalized);
    }
    Some(result)
}

pub trait RuntimeEnvironmentBridge {
    fn get_runtime_environment_state(&mut self) -> Result<RuntimeEnvironmentState, String>;
    fn save_runtime_environment(&mut self, input: &RuntimeEnvironmentSaveInput) -> Result<RuntimeEnvironmentSaveResult, String>;
}

#[derive(Clone, Debug)]
pub struct DesktopRuntimeEnvironmentBridge {
    pub state_path: std::path::PathBuf,
    pub applied_enabled: bool,
    pub applied_overrides: RuntimeEnvironmentOverrides,
}

impl Default for DesktopRuntimeEnvironmentBridge {
    fn default() -> Self {
        Self {
            state_path: crate::apps::desktop::src::main::app::runtime_environment::runtime_environment_path(),
            applied_enabled: false,
            applied_overrides: RuntimeEnvironmentOverrides::new(),
        }
    }
}

pub struct RuntimeEnvironmentSavePreparation {
    pub parsed: crate::apps::desktop::src::main::app::runtime_environment::PersistedRuntimeEnvironment,
    pub needs_relaunch: bool,
}

impl DesktopRuntimeEnvironmentBridge {
    fn user_data_dir(&self) -> Result<&std::path::Path, String> {
        if self.state_path.file_name().and_then(|name| name.to_str()) != Some("runtime-environment.json") {
            return Err("Invalid desktop runtime environment configuration path".to_string());
        }
        self.state_path.parent().ok_or_else(|| "Runtime environment configuration has no parent directory".to_string())
    }

    pub fn prepare_save(&mut self, input: &RuntimeEnvironmentSaveInput) -> Result<RuntimeEnvironmentSavePreparation, RuntimeEnvironmentSaveResult> {
        use crate::apps::desktop::src::main::app::runtime_environment::{are_runtime_environment_overrides_equal, parse_runtime_environment_input, resolve_runtime_environment_overrides, runtime_environment_customization_enabled};
        let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
        if !runtime_environment_customization_enabled(&version, packaged) { return Err(RuntimeEnvironmentSaveResult::Unavailable); }
        let parsed = parse_runtime_environment_input(input.enabled, &input.raw_json)
            .map_err(|error| RuntimeEnvironmentSaveResult::Invalid { code: error.code, message: error.message, field: error.field })?;
        let current = self.get_runtime_environment_state().map_err(|error| RuntimeEnvironmentSaveResult::Error { error })?;
        let home = std::env::var("USERPROFILE").ok().filter(|home| !home.is_empty()).or_else(|| std::env::var("HOME").ok())
            .ok_or_else(|| RuntimeEnvironmentSaveResult::Error { error: "Desktop home directory is unavailable".to_string() })?;
        let resolved = if parsed.enabled { resolve_runtime_environment_overrides(&parsed.overrides, &home) } else { RuntimeEnvironmentOverrides::new() };
        let needs_relaunch = parsed.enabled != current.applied_enabled || !are_runtime_environment_overrides_equal(&resolved, &current.applied_overrides);
        Ok(RuntimeEnvironmentSavePreparation { parsed, needs_relaunch })
    }

    pub fn commit_save(&mut self, prepared: RuntimeEnvironmentSavePreparation) -> Result<RuntimeEnvironmentSaveResult, String> {
        crate::apps::desktop::src::main::app::runtime_environment::write_runtime_environment(&prepared.parsed, self.user_data_dir()?)?;
        let state = self.get_runtime_environment_state()?;
        if prepared.needs_relaunch {
            crate::release::pr_preview_launcher::request_environment_restart(&std::env::args().skip(1).collect::<Vec<_>>())?;
            Ok(RuntimeEnvironmentSaveResult::Relaunching { state })
        } else { Ok(RuntimeEnvironmentSaveResult::Saved { state }) }
    }
}

impl RuntimeEnvironmentBridge for DesktopRuntimeEnvironmentBridge {
    fn get_runtime_environment_state(&mut self) -> Result<RuntimeEnvironmentState, String> {
        let (version, packaged) = crate::release::pr_preview_launcher::host_identity();
        Ok(crate::apps::desktop::src::main::app::runtime_environment::get_runtime_environment_state(&version, packaged, self.user_data_dir()?))
    }

    fn save_runtime_environment(&mut self, input: &RuntimeEnvironmentSaveInput) -> Result<RuntimeEnvironmentSaveResult, String> {
        match self.prepare_save(input) {
            Ok(prepared) => self.commit_save(prepared),
            Err(result) => Ok(result),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeEnvironmentController {
    pub available: bool,
    pub enabled: bool,
    pub overrides: RuntimeEnvironmentOverrides,
    pub applied_enabled: bool,
    pub applied_overrides: RuntimeEnvironmentOverrides,
    pub load_error: Option<String>,
    pub raw_json_on_error: Option<String>,
    pub busy: bool,
}

impl RuntimeEnvironmentController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_state(&mut self, state: &RuntimeEnvironmentState) {
        self.available = state.available;
        self.enabled = state.enabled;
        self.overrides = state.overrides.clone();
        self.applied_enabled = state.applied_enabled;
        self.applied_overrides = state.applied_overrides.clone();
        self.load_error = state.load_error.clone();
        self.raw_json_on_error = state.raw_json.clone();
    }

    pub fn refresh_state(&mut self, bridge: Option<&mut dyn RuntimeEnvironmentBridge>) {
        let Some(bridge) = bridge else {
            return;
        };
        match bridge.get_runtime_environment_state() {
            Ok(state) => self.apply_state(&state),
            Err(error) => self.load_error = Some(error),
        }
    }

    pub fn save(
        &mut self,
        bridge: Option<&mut dyn RuntimeEnvironmentBridge>,
        next_enabled: bool,
        raw_json: &str,
    ) -> RuntimeEnvironmentSaveResult {
        let Some(bridge) = bridge else {
            return RuntimeEnvironmentSaveResult::Unavailable;
        };
        self.busy = true;
        let input = RuntimeEnvironmentSaveInput { enabled: next_enabled, raw_json: raw_json.to_string() };
        let result = match bridge.save_runtime_environment(&input) {
            Ok(result) => result,
            Err(error) => RuntimeEnvironmentSaveResult::Error { error },
        };
        if let RuntimeEnvironmentSaveResult::Saved { state } | RuntimeEnvironmentSaveResult::Relaunching { state } = &result {
            self.apply_state(state);
        }
        self.busy = false;
        result
    }

    /// TS `switchToProduction`: keep a valid non-empty draft, else the current overrides.
    pub fn switch_to_production(
        &mut self,
        bridge: Option<&mut dyn RuntimeEnvironmentBridge>,
        draft_json: Option<&str>,
    ) -> RuntimeEnvironmentSaveResult {
        let parsed_draft = draft_json.and_then(parse_draft_overrides_preview);
        let preserved = match &parsed_draft {
            Some(draft) if !draft.is_empty() => format_runtime_environment_overrides(draft),
            _ => format_runtime_environment_overrides(&self.overrides),
        };
        self.save(bridge, false, &preserved)
    }

    pub fn dismiss_load_error(&mut self) {
        self.load_error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Bridge {
        state: Result<RuntimeEnvironmentState, String>,
        saves: Vec<RuntimeEnvironmentSaveInput>,
        save_result: Result<RuntimeEnvironmentSaveResult, String>,
    }

    impl RuntimeEnvironmentBridge for Bridge {
        fn get_runtime_environment_state(&mut self) -> Result<RuntimeEnvironmentState, String> {
            self.state.clone()
        }
        fn save_runtime_environment(&mut self, input: &RuntimeEnvironmentSaveInput) -> Result<RuntimeEnvironmentSaveResult, String> {
            self.saves.push(input.clone());
            self.save_result.clone()
        }
    }

    fn state(enabled: bool) -> RuntimeEnvironmentState {
        RuntimeEnvironmentState {
            available: true,
            enabled,
            overrides: RuntimeEnvironmentOverrides::new(),
            applied_enabled: enabled,
            applied_overrides: RuntimeEnvironmentOverrides::new(),
            load_error: None,
            raw_json: None,
        }
    }

    #[core::prelude::v1::test]
    fn formats_and_parses_drafts() {
        assert_eq!(format_runtime_environment_overrides(&RuntimeEnvironmentOverrides::new()), "");
        let mut overrides = RuntimeEnvironmentOverrides::new();
        overrides.insert("KIMI_CODE_HOME".to_string(), "/h".to_string());
        assert_eq!(format_runtime_environment_overrides(&overrides), "{\n  \"KIMI_CODE_HOME\": \"/h\"\n}\n");

        let bare = parse_draft_overrides_preview(
            "{\"KIMI_CODE_OAUTH_HOST\":\" 1 \",\"KIMI_CODE_BASE_URL\":null,\"KIMI_CODE_HOME\":\" \"}",
        )
        .unwrap();
        assert_eq!(bare.get("KIMI_CODE_OAUTH_HOST").map(String::as_str), Some("1"));
        assert!(!bare.contains_key("KIMI_CODE_BASE_URL"));
        assert!(!bare.contains_key("KIMI_CODE_HOME"));
        let wrapped = parse_draft_overrides_preview(
            "{\"enabled\":true,\"overrides\":{\"KIMI_CODE_OAUTH_HOST\":\"2\"}}",
        )
        .unwrap();
        assert_eq!(wrapped.get("KIMI_CODE_OAUTH_HOST").map(String::as_str), Some("2"));
        // A non-wrapper object with an "overrides" key alongside others is parsed as a map.
        assert!(parse_draft_overrides_preview("{\"overrides\":{}, \"A\":\"x\"}").is_none());
        assert!(parse_draft_overrides_preview("not json").is_none());
        assert!(parse_draft_overrides_preview("[1]").is_none());
        assert!(parse_draft_overrides_preview("{\"UNKNOWN_KEY\":\"x\"}").is_none());
        assert!(parse_draft_overrides_preview("{\"A\":1}").is_none());
        assert_eq!(parse_draft_overrides_preview("   ").unwrap(), RuntimeEnvironmentOverrides::new());
        let home = parse_draft_overrides_preview("{\"KIMI_CODE_HOME\":\"~\\\\x\"}").unwrap();
        assert!(!home.get("KIMI_CODE_HOME").unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn controller_refreshes_saves_and_switches() {
        let mut controller = RuntimeEnvironmentController::new();
        let mut bridge = Bridge {
            state: Ok(RuntimeEnvironmentState { enabled: true, ..state(true) }),
            saves: vec![],
            save_result: Ok(RuntimeEnvironmentSaveResult::Saved { state: state(false) }),
        };
        controller.refresh_state(Some(&mut bridge));
        assert!(controller.available);
        assert!(controller.enabled);

        let result = controller.save(Some(&mut bridge), true, "{}");
        assert!(matches!(result, RuntimeEnvironmentSaveResult::Saved { .. }));
        assert!(!controller.enabled);
        assert!(!controller.busy);
        assert_eq!(bridge.saves[0].enabled, true);

        // switchToProduction keeps a non-empty draft, otherwise the current overrides.
        controller.overrides.insert("KIMI_CODE_HOME".to_string(), "/kept".to_string());
        controller.switch_to_production(Some(&mut bridge), Some("{\"KIMI_CODE_BASE_URL\":\"2\"}"));
        assert!(bridge.saves[1].raw_json.contains("KIMI_CODE_BASE_URL"));
        // The saved result replaced the controller overrides; seed one again.
        controller.overrides.insert("KIMI_CODE_HOME".to_string(), "/kept".to_string());
        controller.switch_to_production(Some(&mut bridge), Some("{}"));
        assert!(bridge.saves[2].raw_json.contains("KIMI_CODE_HOME"));
        assert!(!bridge.saves[2].enabled);
    }

    #[core::prelude::v1::test]
    fn unavailable_bridge_and_errors() {
        let mut controller = RuntimeEnvironmentController::new();
        assert_eq!(controller.save(None, true, "{}"), RuntimeEnvironmentSaveResult::Unavailable);
        controller.refresh_state(None);
        let mut bridge = Bridge {
            state: Err("no state".to_string()),
            saves: vec![],
            save_result: Err("save failed".to_string()),
        };
        controller.refresh_state(Some(&mut bridge));
        assert!(!controller.available);
        assert_eq!(
            controller.save(Some(&mut bridge), true, "{}"),
            RuntimeEnvironmentSaveResult::Error { error: "save failed".to_string() }
        );
        assert!(!controller.busy);

        controller.load_error = Some("bad".to_string());
        controller.dismiss_load_error();
        assert_eq!(controller.load_error, None);
    }
}
