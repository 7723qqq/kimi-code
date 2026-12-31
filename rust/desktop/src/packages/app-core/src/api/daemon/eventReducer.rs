//! Port of packages/app-core/src/api/daemon/eventReducer.ts over JSON state.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

pub struct ReduceContext {
    pub t: Box<dyn Fn(&str, &[(&str, String)]) -> String>,
}

impl Default for ReduceContext {
    fn default() -> Self {
        Self {
            t: Box::new(|key, _params| key.to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompactionStatus {
    pub started_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct KimiClientState {
    pub sessions: Vec<Value>,
    pub active_session_id: Option<String>,
    pub approvals_by_session: BTreeMap<String, Vec<Value>>,
    pub questions_by_session: BTreeMap<String, Vec<Value>>,
    pub goal_by_session: BTreeMap<String, Value>,
    pub goal_judge_by_session: BTreeMap<String, Value>,
    pub goal_version_by_session: BTreeMap<String, f64>,
    pub config: Option<Value>,
    pub warnings: Vec<String>,
}

pub fn create_initial_state() -> KimiClientState {
    KimiClientState::default()
}

pub const AGENT_ERROR_TITLE_KEYS: [(&str, &str); 7] = [
    ("provider.connection_error", "connection"),
    ("provider.auth_error", "auth"),
    ("provider.rate_limit", "rateLimit"),
    ("provider.overloaded", "overloaded"),
    ("provider.filtered", "filtered"),
    ("provider.api_error", "api"),
    ("context.overflow", "contextOverflow"),
];

fn notice_title_key(code: &str) -> Option<&'static str> {
    if code == "compaction.failed" {
        return Some("compactionFailed");
    }
    AGENT_ERROR_TITLE_KEYS
        .iter()
        .find(|(key, _)| *key == code)
        .map(|(_, title)| *title)
}

pub fn is_model_turn_error_notice(notice: &Value) -> bool {
    let Some(code) = notice.get("code").and_then(Value::as_str) else {
        return false;
    };
    AGENT_ERROR_TITLE_KEYS.iter().any(|(key, _)| *key == code)
}

pub fn build_agent_error_notice(notice: &Value, ctx: &ReduceContext) -> Value {
    let mut details: Vec<Value> = Vec::new();
    if let Some(code) = notice.get("code").and_then(Value::as_str) {
        details.push(serde_json::json!({
            "label": (ctx.t)("warnings.details.code", &[]),
            "value": code,
        }));
    }
    if let Some(detail) = notice.get("detail").and_then(Value::as_str) {
        details.push(serde_json::json!({
            "label": (ctx.t)("warnings.details.details", &[]),
            "value": detail,
        }));
    }
    let title_key = notice
        .get("code")
        .and_then(Value::as_str)
        .and_then(notice_title_key)
        .unwrap_or("title");
    let mut object = Map::new();
    object.insert("severity".to_string(), Value::String("error".to_string()));
    object.insert(
        "title".to_string(),
        Value::String((ctx.t)(&format!("warnings.agentError.{title_key}"), &[])),
    );
    object.insert(
        "message".to_string(),
        Value::String(
            notice
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
    );
    if !details.is_empty() {
        object.insert("details".to_string(), Value::Array(details));
    }
    Value::Object(object)
}

fn is_placeholder_session_usage(usage: Option<&Value>) -> bool {
    let Some(object) = usage.and_then(Value::as_object) else {
        return false;
    };
    ["contextTokens", "contextLimit", "inputTokens", "outputTokens", "turnCount"]
        .iter()
        .all(|key| {
            object
                .get(*key)
                .and_then(Value::as_f64)
                .map(|value| value == 0.0)
                .unwrap_or(false)
        })
}

fn read_string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn session_id_in(value: &Value) -> Option<String> {
    value
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn reduce_app_event(
    state: &KimiClientState,
    event: &Value,
    ctx: &ReduceContext,
) -> KimiClientState {
    let mut next = state.clone();
    let Some(event_object) = event.as_object() else {
        return next;
    };
    let event_type = event_object.get("type").and_then(Value::as_str).unwrap_or("");
    match event_type {
        "sessionCreated" => {
            if let Some(session) = event_object.get("session") {
                if let Some(id) = session_id_in(session) {
                    let exists = next
                        .sessions
                        .iter()
                        .any(|existing| session_id_in(existing).as_deref() == Some(id.as_str()));
                    if !exists {
                        next.sessions.insert(0, session.clone());
                    }
                }
            }
        }
        "sessionDeleted" => {
            if let Some(id) = read_string(event_object.get("sessionId")) {
                next.sessions
                    .retain(|session| session_id_in(session).as_deref() != Some(id.as_str()));
                next.goal_by_session.remove(&id);
                next.goal_version_by_session.remove(&id);
                next.approvals_by_session.remove(&id);
                next.questions_by_session.remove(&id);
                if next.active_session_id.as_deref() == Some(id.as_str()) {
                    next.active_session_id = None;
                }
            }
        }
        "sessionWorkChanged" => {
            let Some(session_id) = read_string(event_object.get("sessionId")) else {
                return next;
            };
            let busy = event_object
                .get("busy")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let pending_override = event_object
                .get("pendingInteraction")
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut pending_interaction: Option<String> = None;
            for session in &mut next.sessions {
                if session_id_in(session).as_deref() != Some(session_id.as_str()) {
                    continue;
                }
                let existing_pending = session
                    .get("pendingInteraction")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let pending = pending_override.clone().unwrap_or_else(|| {
                    if busy {
                        event_object
                            .get("session")
                            .and_then(|value| value.get("pendingInteraction"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or(existing_pending)
                            .unwrap_or_else(|| "none".to_string())
                    } else {
                        "none".to_string()
                    }
                });
                pending_interaction = Some(pending.clone());
                let base = match event_object.get("session") {
                    Some(incoming) if incoming.is_object() => {
                        let mut base = incoming.as_object().cloned().unwrap_or_default();
                        let incoming_model = base
                            .get("model")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if incoming_model.is_empty() {
                            if let Some(old_model) = session.get("model").cloned() {
                                base.insert("model".to_string(), old_model);
                            }
                        }
                        let incoming_usage = base.get("usage").cloned();
                        let old_usage = session.get("usage").cloned();
                        if is_placeholder_session_usage(incoming_usage.as_ref())
                            && !is_placeholder_session_usage(old_usage.as_ref())
                        {
                            if let Some(old_usage) = old_usage {
                                base.insert("usage".to_string(), old_usage);
                            }
                        }
                        let incoming_count = base
                            .get("messageCount")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0);
                        if incoming_count <= 0.0 {
                            if let Some(old_count) = session.get("messageCount").cloned() {
                                base.insert("messageCount".to_string(), old_count);
                            }
                        }
                        if !base.contains_key("pullRequest") {
                            if let Some(old_pr) = session.get("pullRequest").cloned() {
                                base.insert("pullRequest".to_string(), old_pr);
                            }
                        }
                        Value::Object(base)
                    }
                    _ => session.clone(),
                };
                let mut object = match base {
                    Value::Object(map) => map,
                    other => {
                        let mut map = Map::new();
                        map.insert("value".to_string(), other);
                        map
                    }
                };
                object.insert("busy".to_string(), Value::Bool(busy));
                let old_main_turn_active = session.get("mainTurnActive").cloned();
                let old_external_owner = session.get("externalOwner").cloned();
                let incoming_main_turn_active = event_object
                    .get("session")
                    .and_then(|value| value.get("mainTurnActive"))
                    .cloned();
                let main_turn_active = match event_object.get("mainTurnActive") {
                    Some(value) if !value.is_null() => value.clone(),
                    _ => {
                        if busy {
                            incoming_main_turn_active
                                .or(old_main_turn_active)
                                .unwrap_or(Value::Bool(false))
                        } else {
                            Value::Bool(false)
                        }
                    }
                };
                object.insert("mainTurnActive".to_string(), main_turn_active);
                object.insert(
                    "pendingInteraction".to_string(),
                    Value::String(pending),
                );
                match event_object.get("lastTurnReason") {
                    Some(value) if !value.is_null() => {
                        object.insert("lastTurnReason".to_string(), value.clone());
                    }
                    _ => {
                        object.remove("lastTurnReason");
                    }
                }
                if let Some(external_owner) = event_object.get("externalOwner") {
                    if external_owner.is_null() {
                        object.remove("externalOwner");
                    } else {
                        object.insert("externalOwner".to_string(), external_owner.clone());
                    }
                } else if let Some(old_external_owner) = old_external_owner.clone() {
                    object.insert("externalOwner".to_string(), old_external_owner);
                } else {
                    object.remove("externalOwner");
                }
                *session = Value::Object(object);
            }
            match pending_interaction.as_deref() {
                Some("none") => {
                    next.approvals_by_session.remove(&session_id);
                    next.questions_by_session.remove(&session_id);
                }
                Some("question") => {
                    next.approvals_by_session.remove(&session_id);
                }
                _ => {}
            }
        }
        "sessionMetaUpdated" => {
            let Some(session_id) = read_string(event_object.get("sessionId")) else {
                return next;
            };
            let title = event_object.get("title").filter(|value| !value.is_null()).cloned();
            let last_prompt = event_object
                .get("lastPrompt")
                .filter(|value| !value.is_null())
                .cloned();
            for session in &mut next.sessions {
                if session_id_in(session).as_deref() != Some(session_id.as_str()) {
                    continue;
                }
                if let Value::Object(object) = session {
                    if let Some(title) = title.clone() {
                        object.insert("title".to_string(), title);
                    }
                    if let Some(last_prompt) = last_prompt.clone() {
                        object.insert("lastPrompt".to_string(), last_prompt);
                    }
                }
            }
        }
        "approvalRequested" => {
            if let (Some(sid), Some(approval)) = (
                read_string(event_object.get("sessionId")),
                event_object.get("approval"),
            ) {
                let approval_id = approval
                    .get("approvalId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let list = next.approvals_by_session.entry(sid).or_default();
                let exists = approval_id
                    .as_ref()
                    .map(|id| {
                        list.iter()
                            .any(|item| item.get("approvalId").and_then(Value::as_str) == Some(id.as_str()))
                    })
                    .unwrap_or(false);
                if !exists {
                    list.push(approval.clone());
                }
            }
        }
        "questionRequested" => {
            if let (Some(sid), Some(question)) = (
                read_string(event_object.get("sessionId")),
                event_object.get("question"),
            ) {
                let question_id = question
                    .get("questionId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let list = next.questions_by_session.entry(sid).or_default();
                let exists = question_id
                    .as_ref()
                    .map(|id| {
                        list.iter()
                            .any(|item| item.get("questionId").and_then(Value::as_str) == Some(id.as_str()))
                    })
                    .unwrap_or(false);
                if !exists {
                    list.push(question.clone());
                }
            }
        }
        "interactionEnded" => {
            if let (Some(sid), Some(id)) = (
                read_string(event_object.get("sessionId")),
                read_string(event_object.get("interactionId")),
            ) {
                if event_object.get("kind").and_then(Value::as_str) == Some("approval") {
                    if let Some(list) = next.approvals_by_session.get_mut(&sid) {
                        list.retain(|item| {
                            item.get("approvalId").and_then(Value::as_str) != Some(id.as_str())
                        });
                    }
                } else if let Some(list) = next.questions_by_session.get_mut(&sid) {
                    list.retain(|item| {
                        item.get("questionId").and_then(Value::as_str) != Some(id.as_str())
                    });
                }
            }
        }
        "interactionsReset" => {
            if let Some(sid) = read_string(event_object.get("sessionId")) {
                next.approvals_by_session.remove(&sid);
                next.questions_by_session.remove(&sid);
            }
        }
        "configChanged" => {
            if let Some(config) = event_object.get("config") {
                next.config = Some(config.clone());
            }
        }
        "unknown" => {
            let raw = event_object.get("raw");
            let raw_obj = raw.and_then(Value::as_object);
            if raw_obj
                .and_then(|object| object.get("_noop"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                return next;
            }
            let wire_type = raw_obj
                .and_then(|object| object.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("(unknown)")
                .to_string();
            if wire_type.starts_with("event.") {
                return next;
            }
            next.warnings.push((ctx.t)(
                "warnings.unhandledEvent",
                &[("type", wire_type)],
            ));
        }
        _ => {}
    }
    next
}

fn clone_state(s: &KimiClientState) -> KimiClientState {
    s.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut base = json!({
            "id": id,
            "model": "m1",
            "usage": {"contextTokens": 1, "contextLimit": 10, "inputTokens": 1, "outputTokens": 1, "turnCount": 1},
            "messageCount": 2,
            "title": "old"
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                base.insert(key.clone(), value.clone());
            }
        }
        base
    }

    #[core::prelude::v1::test]
    fn handles_session_lifecycle_and_meta_updates() {
        let ctx = ReduceContext::default();
        let state = create_initial_state();
        let state = reduce_app_event(&state, &json!({"type": "sessionCreated", "session": session("s1", json!({}))}), &ctx);
        assert_eq!(state.sessions.len(), 1);
        let state = reduce_app_event(&state, &json!({"type": "sessionCreated", "session": session("s1", json!({}))}), &ctx);
        assert_eq!(state.sessions.len(), 1);
        let state = reduce_app_event(&state, &json!({"type": "sessionMetaUpdated", "sessionId": "s1", "title": "new", "lastPrompt": "hi"}), &ctx);
        assert_eq!(state.sessions[0]["title"], "new");
        assert_eq!(state.sessions[0]["lastPrompt"], "hi");
        let state = reduce_app_event(&state, &json!({"type": "sessionDeleted", "sessionId": "s1"}), &ctx);
        assert!(state.sessions.is_empty());
    }

    #[core::prelude::v1::test]
    fn merges_session_work_changes_and_clears_interactions() {
        let ctx = ReduceContext::default();
        let state = KimiClientState {
            sessions: vec![session("s1", json!({"externalOwner": {"pid": 1}}))],
            active_session_id: Some("s1".to_string()),
            ..Default::default()
        };
        let incoming = session("s1", json!({
            "model": "",
            "usage": {"contextTokens": 0, "contextLimit": 0, "inputTokens": 0, "outputTokens": 0, "turnCount": 0},
            "messageCount": 0,
            "pendingInteraction": "approval",
            "mainTurnActive": true
        }));
        let state = reduce_app_event(&state, &json!({
            "type": "sessionWorkChanged", "sessionId": "s1", "busy": true,
            "session": incoming, "lastTurnReason": "done"
        }), &ctx);
        let updated = state.sessions[0].as_object().unwrap();
        assert_eq!(updated["model"], "m1");
        assert_eq!(updated["messageCount"], 2);
        assert_eq!(updated["pendingInteraction"], "approval");
        assert_eq!(updated["busy"], true);
        assert_eq!(updated["mainTurnActive"], true);
        assert_eq!(updated["externalOwner"]["pid"], 1);
        assert_eq!(updated["lastTurnReason"], "done");
        let state = reduce_app_event(&state, &json!({
            "type": "sessionWorkChanged", "sessionId": "s1", "busy": false,
            "externalOwner": null
        }), &ctx);
        let updated = state.sessions[0].as_object().unwrap();
        assert_eq!(updated["pendingInteraction"], "none");
        assert!(!updated.contains_key("externalOwner"));
        assert!(updated.get("lastTurnReason").is_none());
    }

    #[core::prelude::v1::test]
    fn manages_interactions_config_and_unknown_warnings() {
        let ctx = ReduceContext::default();
        let state = create_initial_state();
        let state = reduce_app_event(&state, &json!({"type": "approvalRequested", "sessionId": "s1", "approval": {"approvalId": "a1"}}), &ctx);
        let state = reduce_app_event(&state, &json!({"type": "approvalRequested", "sessionId": "s1", "approval": {"approvalId": "a1"}}), &ctx);
        assert_eq!(state.approvals_by_session["s1"].len(), 1);
        let state = reduce_app_event(&state, &json!({"type": "questionRequested", "sessionId": "s1", "question": {"questionId": "q1"}}), &ctx);
        let state = reduce_app_event(&state, &json!({"type": "interactionEnded", "sessionId": "s1", "kind": "approval", "interactionId": "a1"}), &ctx);
        assert!(state.approvals_by_session["s1"].is_empty());
        assert_eq!(state.questions_by_session["s1"].len(), 1);
        let state = reduce_app_event(&state, &json!({"type": "interactionsReset", "sessionId": "s1"}), &ctx);
        assert!(!state.questions_by_session.contains_key("s1"));
        let state = reduce_app_event(&state, &json!({"type": "configChanged", "config": {"x": 1}}), &ctx);
        assert_eq!(state.config, Some(json!({"x": 1})));
        let state = reduce_app_event(&state, &json!({"type": "unknown", "raw": {"_noop": true}}), &ctx);
        assert!(state.warnings.is_empty());
        let state = reduce_app_event(&state, &json!({"type": "unknown", "raw": {"type": "event.foo"}}), &ctx);
        assert!(state.warnings.is_empty());
        let state = reduce_app_event(&state, &json!({"type": "unknown", "raw": {"type": "weird"}}), &ctx);
        assert_eq!(state.warnings, vec!["warnings.unhandledEvent"]);
    }

    #[core::prelude::v1::test]
    fn builds_agent_error_notices() {
        let notice = json!({"code": "provider.rate_limit", "title": "slow down", "detail": "retry later"});
        assert!(is_model_turn_error_notice(&notice));
        assert!(!is_model_turn_error_notice(&json!({"code": "compaction.failed"})));
        let ctx = ReduceContext::default();
        let built = build_agent_error_notice(&notice, &ctx);
        assert_eq!(built["severity"], "error");
        assert_eq!(built["title"], "warnings.agentError.rateLimit");
        assert_eq!(built["message"], "slow down");
        assert_eq!(built["details"].as_array().unwrap().len(), 2);
        let compaction = build_agent_error_notice(&json!({"title": "x"}), &ctx);
        assert_eq!(compaction["title"], "warnings.agentError.title");
        assert!(compaction.get("details").is_none());
    }
}