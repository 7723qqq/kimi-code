//! Ported from apps/desktop/src/main/types/mod.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct ChangeRow {
    pub status: String,
    pub path: String,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct ContextItemRow {
    pub id: String,
    pub role: String,
    pub segment: String,
    pub sequence: Option<i64>,
    pub name: String,
    pub preview: String,
    pub tokens: i64,
    pub has_media: bool,
}

#[derive(Clone, Debug)]
pub struct GoalRow {
    pub id: String,
    pub objective: String,
    pub completion_criterion: String,
    pub created_at: String,
    pub updated_at: String,
}

pub fn batch_result_status(data: &Value, verb: &str) -> String {
    let succeeded = data.get("succeeded").and_then(Value::as_i64).unwrap_or(0);
    let failed = data.get("failed").and_then(Value::as_i64).unwrap_or(0);
    if failed > 0 {
        let first_err = data
            .get("results")
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().find_map(|r| r.get("error")))
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("");
        tr_fmt_named(initial_locale(), "{verb} {succeeded} 个，失败 {failed} 个: {first_err}", &[("verb", (verb).to_string()), ("succeeded", (succeeded).to_string()), ("failed", (failed).to_string()), ("first_err", (first_err).to_string())])
    } else {
        tr_fmt_named(initial_locale(), "已{verb} {succeeded} 个会话", &[("verb", (verb).to_string()), ("succeeded", (succeeded).to_string())])
    }
}

#[derive(Clone, Debug)]
pub struct WsSkillRow {
    pub name: String,
    pub description: String,
    pub source: String,
    pub workspace_dir: String,
}

#[derive(Clone, Debug)]
pub struct SessionMcpRow {
    pub name: String,
    pub transport: String,
    pub status: String,
    pub tool_count: i64,
    pub error: String,
}

#[derive(Clone, Debug)]
pub struct OperationRow {
    pub id: String,
    pub kind: String,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct CronRow {
    pub id: String,
    pub cron: String,
    pub human_schedule: String,
    pub prompt: String,
    pub next_fire_at: String,
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub efforts: Vec<String>,
    pub default_effort: String,
    pub capabilities: Vec<String>,
    pub max_context_size: i64,
    pub adaptive_thinking: Option<bool>,
}

impl ModelInfo {
    pub fn from_api_value(value: &Value) -> Option<Self> {
        let id = pick_str(value, &["model", "id", "name"]);
        if id.is_empty() {
            return None;
        }
        let strings = |key| value.get(key).and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        Some(Self {
            id,
            label: pick_str(value, &["display_name", "name", "model", "id"]),
            provider: pick_str(value, &["provider"]),
            efforts: strings("support_efforts"),
            default_effort: value.get("default_effort").and_then(Value::as_str).unwrap_or("").to_string(),
            capabilities: strings("capabilities"),
            max_context_size: value.get("max_context_size").and_then(Value::as_f64).unwrap_or(0.0) as i64,
            adaptive_thinking: value.get("adaptive_thinking").and_then(Value::as_bool),
        })
    }
}

#[cfg(test)]
mod model_info_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn api_model_metadata_reaches_the_desktop_catalog() {
        let model = ModelInfo::from_api_value(&json!({
            "model": "provider/model", "display_name": "Model", "provider": "provider",
            "support_efforts": ["low", "high"], "default_effort": "high",
            "capabilities": ["image_in", "always_thinking", "tool_use"],
            "max_context_size": 131072, "adaptive_thinking": false
        })).unwrap();
        assert_eq!(model.id, "provider/model");
        assert_eq!(model.label, "Model");
        assert_eq!(model.provider, "provider");
        assert_eq!(model.efforts, ["low", "high"]);
        assert_eq!(model.default_effort, "high");
        assert_eq!(model.capabilities, ["image_in", "always_thinking", "tool_use"]);
        assert_eq!(model.max_context_size, 131072);
        assert_eq!(model.adaptive_thinking, Some(false));
    }

    #[core::prelude::v1::test]
    fn api_model_aliases_and_missing_metadata_preserve_defaults() {
        assert!(ModelInfo::from_api_value(&json!({"model": " "})).is_none());
        let model = ModelInfo::from_api_value(&json!({"model": "", "id": "fallback"})).unwrap();
        assert_eq!(model.id, "fallback");
        assert_eq!(model.label, "fallback");
        assert!(model.capabilities.is_empty());
        assert!(model.efforts.is_empty());
        assert_eq!(model.max_context_size, 0);
        assert_eq!(model.adaptive_thinking, None);
    }
}

#[derive(Clone)]
pub struct WlPending {
    pub path: String,
    pub project: String,
    pub existing_id: String,
    pub branch: Option<String>,
    pub session_count: i64,
}

pub struct MsPending {
    pub session_id: String,
    pub to_id: String,
    pub to_display: String,
    pub session_type: String,
    pub hint: Option<String>,
    pub warning: Option<String>,
    pub from_model: String,
}

pub struct ChState {
    pub session_id: String,
    pub idle_secs: i64,
    pub tokens: i64,
    pub has_payload: bool,
}

pub struct PendingAfterCompact {
    pub kind: String,
    pub session_id: String,
    pub from_model: String,
    pub to_model: String,
    pub deadline: std::time::Instant,
    pub pre_compact_ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ChildRow {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct ImportCand {
    pub session_id: String,
    pub source: String,
    pub path: String,
    pub cwd: String,
}

#[derive(Clone, Debug)]
pub struct WorktreeRow {
    pub path: String,
    pub name: String,
    pub head: String,
    pub branch: String,
    pub current: bool,
    pub missing: bool,
    pub managed: bool,
}

#[derive(Clone, Debug)]
pub struct ManagedWorkspaceRow {
    pub kind: String,
    pub key: String,
    pub business_id: String,
    pub name: String,
    pub status: String,
    pub current: bool,
    pub disabled: bool,
    pub switchable: bool,
    pub nickname: String,
}

pub fn managed_ws_target_key(target: &Value) -> String {
    if target.get("kind").and_then(Value::as_str) == Some("business") {
        let bid = target
            .get("business_id")
            .or_else(|| target.get("businessId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        format!("business:{bid}")
    } else {
        "personal".to_string()
    }
}

pub fn managed_ws_is_revoked(code: &str) -> bool {
    code == "REASON_BUSINESS_MEMBER_REMOVED" || code == "REASON_BUSINESS_MEMBER_DISABLED"
}

pub fn parse_managed_workspaces(data: &Value) -> (Vec<ManagedWorkspaceRow>, Option<String>) {
    if data.get("kind").and_then(Value::as_str) == Some("error") {
        let msg = data
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        return (Vec::new(), Some(msg));
    }
    let Some(items) = data.get("workspaces").and_then(Value::as_array) else {
        return (
            Vec::new(),
            Some("Failed to fetch workspaces: malformed response.".to_string()),
        );
    };
    let mut rows = Vec::new();
    for e in items {
        let kind = e.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
        if kind != "personal" && kind != "business" {
            continue;
        }
        rows.push(ManagedWorkspaceRow {
            key: e.get("key").and_then(Value::as_str).unwrap_or("").to_string(),
            business_id: e
                .get("business_id")
                .or_else(|| e.get("businessId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            name: e.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            status: e.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
            current: e.get("current").and_then(Value::as_bool).unwrap_or(false),
            disabled: e.get("disabled").and_then(Value::as_bool).unwrap_or(false),
            switchable: e.get("switchable").and_then(Value::as_bool).unwrap_or(true),
            nickname: e
                .get("nickname")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            kind,
        });
    }
    (rows, None)
}

pub fn managed_recent_keys_from_prefs(prefs: &Value) -> Vec<String> {
    prefs
        .get("recentWorkspaceKeys")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .take(10)
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct TurnChangeRow {
    pub path: String,
    pub status: String,
    pub additions: i64,
    pub deletions: i64,
    pub binary: bool,
    pub oversize: bool,
}

#[derive(Clone)]
pub enum SearchItem {
    Workspace { gkey: String, name: String },
    Session(String),
}
