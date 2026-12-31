//! Port of `packages/app-components/src/settings/EdgeGuardPanel.vue` (719 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/EdgeGuardPanel.vue";
pub const TS_LINES: usize = 719;

pub const TS_FUNCTIONS: &[&str] = &[
    "refreshLiveStatus",
    "findFlag",
    "isFlagLocked",
    "patchEdge",
    "patchCompletionGuard",
    "saveRuntimeNumeric",
    "saveGuardRefiner",
    "saveCopilotNumeric",
    "toggleFlag",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const OPTIMIZER_FOLLOW_EFFORT: &str = "__follow__";
pub const DEFAULT_IDLE_UNLOAD_SEC: u64 = 600;
pub const DEFAULT_INTERFERENCE_THRESHOLD: f64 = 0.02;
pub const DEFAULT_OPTIMIZER_TIMEOUT_SEC: u64 = 90;
pub const DEFAULT_DRAFT_REVIEW_TIMEOUT_MIN: u64 = 20;

pub fn default_edge_enabled(value: Option<bool>) -> bool {
    value != Some(false)
}

pub fn default_completion_guard_enabled(value: Option<bool>) -> bool {
    value == Some(true)
}

pub fn edge_guard_panel_el(rows: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut panel = div().flex().flex_col().gap(px(8.));
    for row in rows {
        panel = panel.child(row);
    }
    panel
}

pub trait EdgeGuardHost {
    fn config(&self) -> Value;
    fn update_config(&mut self, patch: &Value);
    fn set_experimental_flag(&mut self, id: &str, enabled: bool);
    fn get_edge_status(&mut self) -> Option<Value>;
}

#[derive(Default)]
pub struct DesktopEdgeGuardHost {
    pub config_val: Value,
    pub flags: std::collections::BTreeMap<String, bool>,
}

impl EdgeGuardHost for DesktopEdgeGuardHost {
    fn config(&self) -> Value {
        let mut config = self.config_val.clone();
        let store = crate::packages::app_client::src::stores::config::config_store();
        if let (Some(config), Some(meta)) = (config.as_object_mut(), store.borrow().server_meta.as_ref()) {
            for key in ["experimentalFeatures", "experimentalFlags", "experimentalBeta"] {
                if let Some(value) = meta.get(key) { config.insert(key.into(), value.clone()); }
            }
        }
        config
    }
    fn update_config(&mut self, patch: &Value) {
        use crate::packages::app_components::src::composables::desktopHost as host;
        let store = crate::packages::app_client::src::stores::config::config_store();
        let mut store = store.borrow_mut();
        if store.update_config_now(patch, &mut |patch| host::call("setConfig", json!([patch]))) {
            self.config_val = store.config.clone().unwrap_or(Value::Null);
        }
    }
    fn set_experimental_flag(&mut self, id: &str, enabled: bool) {
        use crate::packages::app_client::src::stores::config::{plan_experimental_flag, BetaMaster, ServerExperimentalFeature};
        use crate::packages::app_components::src::composables::desktopHost as host;
        let result = (|| {
            let meta = host::call("getMeta", json!([]))?;
            let features: Vec<_> = meta.get("experimentalFeatures").and_then(Value::as_array).into_iter().flatten().map(|feature| ServerExperimentalFeature {
                id: host::string(feature, "id"), effect_timing: host::string(feature, "effectTiming"), active: host::boolean(feature, "active"), enabled: host::boolean(feature, "enabled"),
                config_value: feature.get("configValue").and_then(Value::as_bool), stage: host::string(feature, "stage"), source: host::string(feature, "source"),
            }).collect();
            let existing = features.iter().find(|feature| feature.id == id);
            if existing.is_some_and(|feature| matches!(feature.source.as_str(), "env" | "master-env")) { return Err("experimental flag is locked by its environment".to_string()); }
            let master = meta.get("experimentalBeta").filter(|value| value.is_object()).map(|value| BetaMaster { enabled: host::boolean(value, "enabled"), source: host::string(value, "source") });
            let plan = plan_experimental_flag(id, enabled, existing, master.as_ref(), &features);
            let bucket = plan.bucket_patch.ok_or("experimental beta is locked by its environment")?;
            let profile = meta.get("experimentalBeta").and_then(|beta| beta.get("profile")).and_then(Value::as_str).unwrap_or("desktop");
            let mut profiles = Map::new(); profiles.insert(profile.into(), json!(bucket));
            let next = host::call("setConfig", json!([{ "experimental": profiles }]))?;
            self.config_val = next.clone();
            let store = crate::packages::app_client::src::stores::config::config_store();
            store.borrow_mut().config = Some(next);
            let meta = host::call("getMeta", json!([]))?;
            self.flags = meta.get("experimentalFlags").and_then(Value::as_object).into_iter().flatten().filter_map(|(key, value)| value.as_bool().map(|value| (key.clone(), value))).collect();
            store.borrow_mut().server_meta = Some(meta);
            Ok::<_, String>(())
        })();
        if let Err(error) = result { host::warn(&error); }
    }
    fn get_edge_status(&mut self) -> Option<Value> {
        use crate::packages::app_components::src::composables::desktopHost as host;
        host::call("getEdgeStatus", json!([])).map_err(|error| host::warn(&error)).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeGuardOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireMatrixRow {
    pub family: String,
    pub prefill: String,
    pub channel: String,
    pub fold: String,
    pub cache: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeGuardDirectoryEntry {
    pub id: String,
    pub title: String,
    pub desc: String,
    pub badge: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeGuardPanelState {
    pub config: Value,
    pub edge_idle_unload_sec: f64,
    pub edge_interference_threshold: f64,
    pub cg_refiner_model: String,
    pub optimizer_effort: String,
    pub optimizer_timeout_seconds: f64,
    pub draft_review_timeout_minutes: f64,
    pub saving_copilot: bool,
    pub saving_guard: bool,
    pub saving_runtime: bool,
    pub live_status: Option<Value>,
    pub subpage: Option<String>,
}

impl Default for EdgeGuardPanelState {
    fn default() -> Self {
        Self {
            config: json!({}),
            edge_idle_unload_sec: DEFAULT_IDLE_UNLOAD_SEC as f64,
            edge_interference_threshold: DEFAULT_INTERFERENCE_THRESHOLD,
            cg_refiner_model: String::new(),
            optimizer_effort: OPTIMIZER_FOLLOW_EFFORT.to_string(),
            optimizer_timeout_seconds: DEFAULT_OPTIMIZER_TIMEOUT_SEC as f64,
            draft_review_timeout_minutes: DEFAULT_DRAFT_REVIEW_TIMEOUT_MIN as f64,
            saving_copilot: false,
            saving_guard: false,
            saving_runtime: false,
            live_status: None,
            subpage: None,
        }
    }
}

fn object_of<'a>(value: &'a Value, key: &str) -> Option<&'a Map<String, Value>> {
    value.get(key).and_then(Value::as_object)
}

fn number_or(value: Option<&Value>, fallback: f64) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(fallback)
}

fn merge_patch(base: Option<&Map<String, Value>>, patch: &Value) -> Value {
    let mut next = base.cloned().unwrap_or_default();
    if let Some(patch) = patch.as_object() {
        for (key, value) in patch {
            if value.is_null() {
                next.remove(key);
            } else {
                next.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(next)
}

impl EdgeGuardPanelState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync_from_config(&mut self, host: &dyn EdgeGuardHost) {
        self.config = host.config();
        let edge = object_of(&self.config, "edge").cloned().unwrap_or_default();
        self.edge_idle_unload_sec =
            (number_or(edge.get("idleUnloadMs"), (DEFAULT_IDLE_UNLOAD_SEC * 1000) as f64) / 1000.0)
                .round();
        self.edge_interference_threshold = number_or(
            edge.get("interferenceThreshold"),
            DEFAULT_INTERFERENCE_THRESHOLD,
        );

        let cg = object_of(&self.config, "completionGuard").cloned().unwrap_or_default();
        self.cg_refiner_model = cg
            .get("refinerModel")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let po = object_of(&self.config, "promptOptimizer").cloned().unwrap_or_default();
        let effort = po
            .get("effort")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        self.optimizer_effort = if effort.is_empty() {
            OPTIMIZER_FOLLOW_EFFORT.to_string()
        } else {
            effort.to_string()
        };
        self.optimizer_timeout_seconds =
            (number_or(po.get("timeoutMs"), (DEFAULT_OPTIMIZER_TIMEOUT_SEC * 1000) as f64) / 1000.0)
                .round();

        let dr = object_of(&self.config, "draftReview").cloned().unwrap_or_default();
        self.draft_review_timeout_minutes = (number_or(
            dr.get("timeoutMs"),
            (DEFAULT_DRAFT_REVIEW_TIMEOUT_MIN * 60_000) as f64,
        ) / 60_000.0)
            .round()
            .max(1.0);
    }

    pub fn on_mounted(&mut self, host: &mut dyn EdgeGuardHost) {
        self.sync_from_config(host);
        self.refresh_live_status(host);
    }

    pub fn refresh_live_status(&mut self, host: &mut dyn EdgeGuardHost) {
        self.live_status = host.get_edge_status();
    }

    fn cfg<'a>(&'a self, key: &str) -> &'a Map<String, Value> {
        static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
        object_of(&self.config, key).unwrap_or_else(|| EMPTY.get_or_init(Map::new))
    }

    fn cfg_bool_default(&self, section: &str, key: &str, default_true: bool) -> bool {
        match self.cfg(section).get(key).and_then(Value::as_bool) {
            Some(value) => value,
            None => default_true,
        }
    }

    pub fn edge_enabled(&self) -> bool {
        default_edge_enabled(self.cfg("edge").get("enabled").and_then(Value::as_bool))
    }

    pub fn edge_mode(&self) -> String {
        self.cfg("edge")
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("auto")
            .to_string()
    }

    pub fn edge_quant(&self) -> String {
        self.cfg("edge")
            .get("quant")
            .and_then(Value::as_str)
            .unwrap_or("nvfp4")
            .to_string()
    }

    pub fn edge_guard_mode(&self) -> String {
        self.cfg("edge")
            .get("guardMode")
            .and_then(Value::as_str)
            .unwrap_or("shadow")
            .to_string()
    }

    pub fn edge_fact_card_distill(&self) -> bool {
        self.cfg_bool_default("edge", "factCardDistill", true)
    }

    pub fn edge_guardian(&self) -> bool {
        self.cfg_bool_default("edge", "guardian", true)
    }

    pub fn edge_goal_judge(&self) -> bool {
        self.cfg_bool_default("edge", "goalJudge", true)
    }

    pub fn edge_vision_digest(&self) -> bool {
        self.cfg_bool_default("edge", "visionDigest", true)
    }

    pub fn edge_tool_select(&self) -> bool {
        self.cfg_bool_default("edge", "toolSelect", true)
    }

    pub fn edge_knowledge_learner(&self) -> bool {
        self.cfg_bool_default("edge", "knowledgeLearner", true)
    }

    pub fn edge_context_projector(&self) -> bool {
        self.cfg_bool_default("edge", "contextProjector", true)
    }

    pub fn edge_local_refiner(&self) -> bool {
        self.cfg("edge")
            .get("localRefiner")
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub fn auto_review_reviewer(&self) -> String {
        self.cfg("autoReview")
            .get("reviewer")
            .and_then(Value::as_str)
            .unwrap_or("llm")
            .to_string()
    }

    pub fn cg_enabled(&self) -> bool {
        default_completion_guard_enabled(
            self.cfg("completionGuard").get("enabled").and_then(Value::as_bool),
        )
    }

    pub fn cg_mode(&self) -> String {
        self.cfg("completionGuard")
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("msg_only")
            .to_string()
    }

    pub fn cg_host_verify(&self) -> bool {
        self.cfg_bool_default("completionGuard", "injectHostVerifyResult", true)
    }

    pub fn cg_proactive(&self) -> bool {
        self.cfg_bool_default("completionGuard", "proactiveCheckpoints", true)
    }

    pub fn cg_rehydrate(&self) -> bool {
        self.cfg_bool_default("completionGuard", "rehydrateAfterCompaction", true)
    }

    pub fn cg_refiner_enabled(&self) -> bool {
        self.cfg("completionGuard")
            .get("refinerEnabled")
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub fn find_flag(&self, id: &str) -> Option<Value> {
        self.config
            .get("experimentalFeatures")
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("id").and_then(Value::as_str) == Some(id))
                    .cloned()
            })
    }

    pub fn is_flag_locked(&self, id: &str) -> bool {
        self.find_flag(id).is_some_and(|flag| {
            matches!(
                flag.get("source").and_then(Value::as_str),
                Some("env") | Some("master-env")
            )
        })
    }

    fn experimental_flag_enabled(&self, id: &str) -> bool {
        if let Some(flag) = self.find_flag(id) {
            if let Some(enabled) = flag.get("enabled").and_then(Value::as_bool) {
                return enabled;
            }
        }
        self.config
            .get("experimentalFlags")
            .and_then(|flags| flags.get(id))
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub fn prompt_prediction_enabled(&self) -> bool {
        self.experimental_flag_enabled("prompt_prediction")
    }

    pub fn prompt_optimizer_enabled(&self) -> bool {
        self.experimental_flag_enabled("prompt_optimizer")
    }

    pub fn auto_review_enabled(&self) -> bool {
        self.experimental_flag_enabled("auto_review")
    }

    pub fn associative_memory_enabled(&self) -> bool {
        self.experimental_flag_enabled("associative_memory")
    }

    pub fn auto_session_title_enabled(&self) -> bool {
        self.config
            .get("autoSessionTitle")
            .and_then(Value::as_bool)
            != Some(false)
    }

    pub fn runtime_mode_options(&self, locale: Locale) -> Vec<EdgeGuardOption> {
        vec![
            EdgeGuardOption {
                value: "auto".into(),
                label: t(locale, "settings.edgeGuard.runtime.modeAuto").to_string(),
            },
            EdgeGuardOption {
                value: "native".into(),
                label: t(locale, "settings.edgeGuard.runtime.modeNative").to_string(),
            },
            EdgeGuardOption {
                value: "off".into(),
                label: t(locale, "settings.edgeGuard.runtime.modeOff").to_string(),
            },
        ]
    }

    pub fn quant_options(&self) -> Vec<EdgeGuardOption> {
        vec![
            EdgeGuardOption { value: "nvfp4".into(), label: "NVFP4 W4A4 (~3.3 GiB)".into() },
            EdgeGuardOption { value: "q4k".into(), label: "Q4_K_M (~8.1 GiB)".into() },
        ]
    }

    pub fn guard_mode_options(&self) -> Vec<EdgeGuardOption> {
        ["off", "shadow", "warn", "block"]
            .into_iter()
            .map(|value| EdgeGuardOption { value: value.into(), label: value.into() })
            .collect()
    }

    pub fn cg_mode_options(&self) -> Vec<EdgeGuardOption> {
        [
            "off",
            "observe",
            "msg_only",
            "thinking_only",
            "thinking_and_msg",
            "prefill_thinking",
        ]
        .into_iter()
        .map(|value| EdgeGuardOption { value: value.into(), label: value.into() })
        .collect()
    }

    pub fn optimizer_effort_options(&self, locale: Locale) -> Vec<EdgeGuardOption> {
        let mut out = vec![EdgeGuardOption {
            value: OPTIMIZER_FOLLOW_EFFORT.into(),
            label: t(locale, "settings.edgeGuard.copilot.followMain").to_string(),
        }];
        for value in ["off", "on", "low", "medium", "high", "xhigh", "max"] {
            out.push(EdgeGuardOption { value: value.into(), label: value.into() });
        }
        out
    }

    pub fn reviewer_options(&self) -> Vec<EdgeGuardOption> {
        vec![
            EdgeGuardOption { value: "llm".into(), label: "llm".into() },
            EdgeGuardOption {
                value: "edge_necessary".into(),
                label: "edge_necessary (4B)".into(),
            },
        ]
    }

    pub fn wire_matrix(&self) -> Vec<WireMatrixRow> {
        self.live_status
            .as_ref()
            .and_then(|status| status.get("wireMatrix"))
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        let get_str = |key: &str| {
                            row.get(key)
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string()
                        };
                        let prefill = if row
                            .get("allowPrefillThinking")
                            .and_then(Value::as_bool)
                            == Some(true)
                        {
                            "on"
                        } else {
                            "off"
                        };
                        let read = row
                            .get("cacheReadMultiplier")
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "".into());
                        let write = row
                            .get("cacheWriteMultiplier")
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "".into());
                        WireMatrixRow {
                            family: get_str("label"),
                            prefill: prefill.to_string(),
                            channel: get_str("refinerInjectionChannel"),
                            fold: get_str("thinkingFoldStrategy"),
                            cache: format!("{read}x / {write}x"),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn directory_entries(&self, locale: Locale) -> Vec<EdgeGuardDirectoryEntry> {
        let copilot_enabled = [
            self.prompt_optimizer_enabled(),
            self.prompt_prediction_enabled(),
            self.auto_review_enabled(),
            self.associative_memory_enabled(),
        ]
        .into_iter()
        .filter(|enabled| *enabled)
        .count();
        vec![
            EdgeGuardDirectoryEntry {
                id: "runtime".into(),
                title: t(locale, "settings.edgeGuard.entries.runtimeTitle").to_string(),
                desc: t(locale, "settings.edgeGuard.entries.runtimeDesc").to_string(),
                badge: if self.edge_enabled() {
                    format!("{} · {}", self.edge_quant().to_uppercase(), self.edge_mode())
                } else {
                    "off".into()
                },
            },
            EdgeGuardDirectoryEntry {
                id: "guard".into(),
                title: t(locale, "settings.edgeGuard.entries.guardTitle").to_string(),
                desc: t(locale, "settings.edgeGuard.entries.guardDesc").to_string(),
                badge: if self.cg_enabled() {
                    format!("{} · {}", self.cg_mode(), self.edge_guard_mode())
                } else {
                    "off".into()
                },
            },
            EdgeGuardDirectoryEntry {
                id: "returnShaping".into(),
                title: t(locale, "settings.edgeGuard.entries.returnShapingTitle").to_string(),
                desc: t(locale, "settings.edgeGuard.entries.returnShapingDesc").to_string(),
                badge: if self.edge_fact_card_distill() {
                    "FactCard ON".into()
                } else {
                    "FactCard OFF".into()
                },
            },
            EdgeGuardDirectoryEntry {
                id: "copilot".into(),
                title: t(locale, "settings.edgeGuard.entries.copilotTitle").to_string(),
                desc: t(locale, "settings.edgeGuard.entries.copilotDesc").to_string(),
                badge: format!("{copilot_enabled}/4"),
            },
        ]
    }

    pub fn patch_edge(&mut self, host: &mut dyn EdgeGuardHost, patch: Value) {
        let merged = merge_patch(object_of(&self.config, "edge"), &patch);
        host.update_config(&json!({ "edge": merged }));
        self.sync_from_config(host);
        self.refresh_live_status(host);
    }

    pub fn patch_edge_field(&mut self, host: &mut dyn EdgeGuardHost, key: &str, value: Value) {
        let mut patch = Map::new();
        patch.insert(key.to_string(), value);
        self.patch_edge(host, Value::Object(patch));
    }

    pub fn patch_completion_guard(&mut self, host: &mut dyn EdgeGuardHost, patch: Value) {
        let merged = merge_patch(object_of(&self.config, "completionGuard"), &patch);
        host.update_config(&json!({ "completionGuard": merged }));
        self.sync_from_config(host);
    }

    pub fn patch_completion_guard_field(
        &mut self,
        host: &mut dyn EdgeGuardHost,
        key: &str,
        value: Value,
    ) {
        let mut patch = Map::new();
        patch.insert(key.to_string(), value);
        self.patch_completion_guard(host, Value::Object(patch));
    }

    pub fn save_runtime_numeric(&mut self, host: &mut dyn EdgeGuardHost) {
        self.saving_runtime = true;
        let sec = if self.edge_idle_unload_sec.is_finite() {
            self.edge_idle_unload_sec
        } else {
            0.0
        };
        let idle_ms = 0.0_f64.max(sec.round()) * 1000.0;
        let raw = if self.edge_interference_threshold.is_finite() {
            self.edge_interference_threshold
        } else {
            0.0
        };
        let thresh = if raw == 0.0 { 0.02 } else { raw }.clamp(0.0, 1.0);
        self.patch_edge(
            host,
            json!({
                "idleUnloadMs": idle_ms,
                "interferenceThreshold": thresh,
            }),
        );
        self.saving_runtime = false;
    }

    pub fn save_guard_refiner(&mut self, host: &mut dyn EdgeGuardHost) {
        self.saving_guard = true;
        let trimmed = self.cg_refiner_model.trim();
        let value = if trimmed.is_empty() {
            Value::Null
        } else {
            json!(trimmed)
        };
        self.patch_completion_guard(host, json!({ "refinerModel": value }));
        self.saving_guard = false;
    }

    pub fn save_copilot_numeric(&mut self, host: &mut dyn EdgeGuardHost) {
        self.saving_copilot = true;
        let timeout_sec = if self.optimizer_timeout_seconds.is_finite() {
            self.optimizer_timeout_seconds
        } else {
            90.0
        };
        let normalized_timeout = if timeout_sec == 0.0 { 90.0 } else { timeout_sec };
        let timeout_ms = normalized_timeout.round().clamp(10.0, 3600.0) * 1000.0;
        let dr_minutes = if self.draft_review_timeout_minutes.is_finite() {
            self.draft_review_timeout_minutes
        } else {
            20.0
        };
        let normalized_minutes = if dr_minutes == 0.0 { 20.0 } else { dr_minutes };
        let dr_timeout_ms = normalized_minutes.round().max(1.0) * 60_000.0;
        let mut optimizer = Map::new();
        if self.optimizer_effort != OPTIMIZER_FOLLOW_EFFORT {
            let effort = self.optimizer_effort.trim();
            if !effort.is_empty() {
                optimizer.insert("effort".into(), json!(effort));
            }
        }
        optimizer.insert("timeoutMs".into(), json!(timeout_ms));
        host.update_config(&json!({
            "promptOptimizer": Value::Object(optimizer),
            "draftReview": { "timeoutMs": dr_timeout_ms }
        }));
        self.sync_from_config(host);
        self.saving_copilot = false;
    }

    pub fn toggle_flag(&mut self, host: &mut dyn EdgeGuardHost, id: &str, on: bool) {
        host.set_experimental_flag(id, on);
        self.sync_from_config(host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        config: Value,
        updated: Vec<Value>,
        flags: Vec<(String, bool)>,
        status: Option<Value>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                config: json!({
                    "edge": {
                        "idleUnloadMs": 600000,
                        "interferenceThreshold": 0.02,
                        "guardMode": "shadow",
                        "factCardDistill": true
                    },
                    "completionGuard": { "enabled": true, "mode": "msg_only", "refinerModel": " old " },
                    "promptOptimizer": { "effort": " low ", "timeoutMs": 90000 },
                    "draftReview": { "timeoutMs": 1200000 },
                    "experimentalFeatures": [
                        { "id": "prompt_optimizer", "enabled": true, "source": "env" },
                        { "id": "auto_review", "enabled": false, "source": "user" }
                    ],
                    "experimentalFlags": { "prompt_prediction": true, "associative_memory": true },
                    "autoSessionTitle": true
                }),
                updated: Vec::new(),
                flags: Vec::new(),
                status: None,
            }
        }
    }

    impl EdgeGuardHost for Host {
        fn config(&self) -> Value {
            self.config.clone()
        }
        fn update_config(&mut self, patch: &Value) {
            self.updated.push(patch.clone());
            let mut base = self.config.as_object().cloned().unwrap_or_default();
            if let Some(patch_obj) = patch.as_object() {
                for (key, value) in patch_obj {
                    base.insert(key.clone(), value.clone());
                }
            }
            self.config = Value::Object(base);
        }
        fn set_experimental_flag(&mut self, id: &str, enabled: bool) {
            self.flags.push((id.to_string(), enabled));
            let mut flags = self.config["experimentalFlags"].as_object().cloned().unwrap_or_default();
            flags.insert(id.to_string(), json!(enabled));
            self.config["experimentalFlags"] = Value::Object(flags);
            if let Some(features) = self.config["experimentalFeatures"].as_array_mut() {
                for feature in features {
                    if feature.get("id").and_then(Value::as_str) == Some(id) {
                        feature["enabled"] = json!(enabled);
                    }
                }
            }
        }
        fn get_edge_status(&mut self) -> Option<Value> {
            self.status.clone()
        }
    }

    #[core::prelude::v1::test]
    fn applies_edge_and_completion_guard_defaults() {
        assert!(default_edge_enabled(None));
        assert!(default_edge_enabled(Some(true)));
        assert!(!default_edge_enabled(Some(false)));
        assert!(!default_completion_guard_enabled(None));
        assert!(default_completion_guard_enabled(Some(true)));
    }

    #[core::prelude::v1::test]
    fn syncs_config_getters_and_directory_badges() {
        let host = Host::default();
        let mut state = EdgeGuardPanelState::new();
        state.sync_from_config(&host);
        assert_eq!(state.edge_idle_unload_sec, 600.0);
        assert_eq!(state.edge_interference_threshold, 0.02);
        assert_eq!(state.cg_refiner_model, " old ");
        assert_eq!(state.optimizer_effort, "low");
        assert_eq!(state.optimizer_timeout_seconds, 90.0);
        assert_eq!(state.draft_review_timeout_minutes, 20.0);
        assert!(state.edge_enabled());
        assert_eq!(state.edge_mode(), "auto");
        assert_eq!(state.edge_quant(), "nvfp4");
        assert_eq!(state.edge_guard_mode(), "shadow");
        assert!(state.edge_fact_card_distill());
        assert!(state.edge_guardian());
        assert!(state.cg_enabled());
        assert_eq!(state.cg_mode(), "msg_only");
        assert!(state.prompt_optimizer_enabled());
        assert!(state.prompt_prediction_enabled());
        assert!(!state.auto_review_enabled());
        assert!(state.associative_memory_enabled());
        assert!(state.is_flag_locked("prompt_optimizer"));
        assert!(!state.is_flag_locked("auto_review"));
        assert!(state.auto_session_title_enabled());
        assert_eq!(state.auto_review_reviewer(), "llm");

        let entries = state.directory_entries(Locale::En);
        assert_eq!(entries[0].badge, "NVFP4 · auto");
        assert_eq!(entries[1].badge, "msg_only · shadow");
        assert_eq!(entries[2].badge, "FactCard ON");
        assert_eq!(entries[3].badge, "3/4");
        assert_eq!(state.runtime_mode_options(Locale::En).len(), 3);
        assert_eq!(state.quant_options().len(), 2);
        assert_eq!(state.guard_mode_options().len(), 4);
        assert_eq!(state.cg_mode_options().len(), 6);
        assert_eq!(state.optimizer_effort_options(Locale::En)[0].value, OPTIMIZER_FOLLOW_EFFORT);
        assert_eq!(state.reviewer_options().len(), 2);
    }

    #[core::prelude::v1::test]
    fn patches_edge_and_guard_and_refreshes_status() {
        let mut host = Host::default();
        host.status = Some(json!({
            "wireMatrix": [{
                "label": "deepseek",
                "allowPrefillThinking": true,
                "refinerInjectionChannel": "thinking",
                "thinkingFoldStrategy": "keep",
                "cacheReadMultiplier": 2,
                "cacheWriteMultiplier": 1.5
            }]
        }));
        let mut state = EdgeGuardPanelState::new();
        state.on_mounted(&mut host);
        let rows = state.wire_matrix();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].prefill, "on");
        assert_eq!(rows[0].cache, "2x / 1.5x");

        state.patch_edge_field(&mut host, "enabled", json!(false));
        assert!(!state.edge_enabled());
        assert_eq!(host.updated[0]["edge"]["enabled"], json!(false));
        state.patch_completion_guard_field(&mut host, "enabled", json!(false));
        assert!(!state.cg_enabled());
        assert_eq!(host.updated[1]["completionGuard"]["enabled"], json!(false));
    }

    #[core::prelude::v1::test]
    fn saves_numeric_settings_and_refiner_and_toggles_flags() {
        let mut host = Host::default();
        let mut state = EdgeGuardPanelState::new();
        state.on_mounted(&mut host);
        state.edge_idle_unload_sec = 12.6;
        state.edge_interference_threshold = 2.0;
        state.save_runtime_numeric(&mut host);
        assert_eq!(host.updated.last().unwrap()["edge"]["idleUnloadMs"], json!(13000.0));
        assert_eq!(host.updated.last().unwrap()["edge"]["interferenceThreshold"], json!(1.0));
        assert!(!state.saving_runtime);

        state.cg_refiner_model = "  ".into();
        state.save_guard_refiner(&mut host);
        assert!(host.updated.last().unwrap()["completionGuard"].get("refinerModel").is_none());

        state.optimizer_effort = OPTIMIZER_FOLLOW_EFFORT.into();
        state.optimizer_timeout_seconds = 5.0;
        state.draft_review_timeout_minutes = 0.0;
        state.save_copilot_numeric(&mut host);
        let patch = host.updated.last().unwrap();
        assert!(patch["promptOptimizer"].get("effort").is_none());
        assert_eq!(patch["promptOptimizer"]["timeoutMs"], json!(10000.0));
        assert_eq!(patch["draftReview"]["timeoutMs"], json!(1200000.0));
        assert!(!state.saving_copilot);

        state.toggle_flag(&mut host, "auto_review", true);
        assert_eq!(host.flags, vec![("auto_review".to_string(), true)]);
        assert!(state.auto_review_enabled());
    }
}
