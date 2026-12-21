//! Port of `packages/transcript/src/contract/origin.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::transcript::src::model::frame::{
    TranscriptSkillActivation, TranscriptUserOrigin,
};
use crate::packages::transcript::src::model::turn::TurnOrigin;

pub const TS_SOURCE: &str = "packages/transcript/src/contract/origin.ts";
pub const TS_LINES: usize = 183;

pub const TS_FUNCTIONS: &[&str] = &[
    "classifyUserOrigin",
    "isUserSlashOrigin",
    "isVisibleTurnOrigin",
    "isUndoAnchorTurnOrigin",
    "mapTurnOrigin",
    "projectTranscriptUserOrigin",
    "projectTranscriptUserTurnOrigin",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("UserOriginClass", "type"),
    ("classifyUserOrigin", "function"),
    ("isUserSlashOrigin", "function"),
    ("isVisibleTurnOrigin", "function"),
    ("isUndoAnchorTurnOrigin", "function"),
    ("mapTurnOrigin", "function"),
    ("projectTranscriptUserOrigin", "function"),
    ("projectTranscriptUserTurnOrigin", "function"),
];

pub const HIDDEN_USER_ORIGINS: &[&str] = &["injection", "system_trigger", "retry"];
pub const TURN_OPENING_SYSTEM_TRIGGERS: &[&str] = &["goal_continuation", "subagent"];
pub const MARKER_USER_ORIGIN_KINDS: &[&str] = &["skill_activation", "plugin_command", "compaction_summary"];
pub const NON_USER_ORIGIN_KINDS: &[&str] = &["injection", "system_trigger", "retry", "compaction_summary"];
pub const TASK_ORIGIN_KINDS: &[&str] = &["task", "background_task", "task_notification"];

pub fn marker_user_origin(kind: &str) -> Option<&'static str> {
    match kind {
        "skill_activation" | "plugin_command" => Some("skill"),
        "compaction_summary" => Some("compaction"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserOriginClass {
    User,
    OpeningTrigger,
    Hidden,
    Marker,
    Slash,
    Task,
    Other,
}

impl UserOriginClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::OpeningTrigger => "opening_trigger",
            Self::Hidden => "hidden",
            Self::Marker => "marker",
            Self::Slash => "slash",
            Self::Task => "task",
            Self::Other => "other",
        }
    }
}

fn field<'a>(origin: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match origin {
        Some(Value::Object(map)) => map.get(key),
        _ => None,
    }
}

fn kind_field<'a>(origin: Option<&'a Value>) -> Option<&'a Value> {
    field(origin, "kind")
}

fn kind_str<'a>(origin: Option<&'a Value>) -> Option<&'a str> {
    match kind_field(origin) {
        Some(Value::String(kind)) => Some(kind.as_str()),
        _ => None,
    }
}

pub fn is_user_slash_origin(origin: Option<&Value>) -> bool {
    let kind = kind_str(origin);
    (kind == Some("skill_activation") || kind == Some("plugin_command"))
        && field(origin, "trigger").and_then(Value::as_str) == Some("user-slash")
}

pub fn classify_user_origin(origin: Option<&Value>) -> UserOriginClass {
    let kind = kind_field(origin);
    let kind = match kind {
        None => return UserOriginClass::User,
        Some(Value::String(kind)) => kind.as_str(),
        Some(_) => return UserOriginClass::Other,
    };
    if kind == "user" {
        return UserOriginClass::User;
    }
    if kind == "system_trigger" {
        let name = field(origin, "name").and_then(Value::as_str);
        return match name {
            Some(name) if TURN_OPENING_SYSTEM_TRIGGERS.contains(&name) => UserOriginClass::OpeningTrigger,
            _ => UserOriginClass::Hidden,
        };
    }
    if HIDDEN_USER_ORIGINS.contains(&kind) {
        return UserOriginClass::Hidden;
    }
    if is_user_slash_origin(origin) {
        return UserOriginClass::Slash;
    }
    if MARKER_USER_ORIGIN_KINDS.contains(&kind) {
        return UserOriginClass::Marker;
    }
    if TASK_ORIGIN_KINDS.contains(&kind) {
        return UserOriginClass::Task;
    }
    UserOriginClass::Other
}

pub fn is_visible_turn_origin(origin: Option<&Value>) -> bool {
    let kind = kind_str(origin);
    if kind == Some("system_trigger") {
        return match field(origin, "name").and_then(Value::as_str) {
            Some(name) => TURN_OPENING_SYSTEM_TRIGGERS.contains(&name),
            None => false,
        };
    }
    if kind == Some("skill_activation") || kind == Some("plugin_command") {
        return is_user_slash_origin(origin);
    }
    if let Some(kind) = kind {
        if HIDDEN_USER_ORIGINS.contains(&kind) || MARKER_USER_ORIGIN_KINDS.contains(&kind) {
            return false;
        }
    }
    true
}

pub fn is_undo_anchor_turn_origin(origin: Option<&Value>) -> bool {
    match kind_field(origin) {
        None => true,
        Some(Value::String(kind)) if kind == "user" => true,
        _ => is_user_slash_origin(origin),
    }
}

pub fn project_transcript_user_origin(origin: Option<&Value>) -> Option<TranscriptUserOrigin> {
    let kind = kind_str(origin)?;
    if kind != "user" && kind != "skill_activation" {
        return None;
    }
    let client_metadata: Vec<Value> = match field(origin, "clientMetadata") {
        Some(Value::Array(entries)) => entries
            .iter()
            .filter(|entry| matches!(entry, Value::Object(_)))
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    if kind == "skill_activation" {
        if field(origin, "trigger").and_then(Value::as_str) != Some("user-slash") {
            return None;
        }
        let skill_name = match field(origin, "skillName") {
            Some(Value::String(name)) if !name.is_empty() => name.clone(),
            _ => return None,
        };
        let skill_args = field(origin, "skillArgs").and_then(Value::as_str).map(str::to_string);
        return Some(TranscriptUserOrigin::SkillActivation {
            trigger: "user-slash",
            skill_name,
            skill_args,
            client_metadata: if client_metadata.is_empty() { None } else { Some(client_metadata) },
        });
    }
    let has_activations = matches!(field(origin, "skillActivations"), Some(Value::Array(_)));
    if !has_activations && client_metadata.is_empty() {
        return Some(TranscriptUserOrigin::User { client_metadata: None, skill_activations: None });
    }
    let mut skill_activations = Vec::new();
    if let Some(Value::Array(activations)) = field(origin, "skillActivations") {
        for activation in activations {
            let Some(object) = activation.as_object() else { continue; };
            let Some(Value::String(skill_name)) = object.get("skillName") else { continue; };
            let skill_args = object.get("skillArgs").and_then(Value::as_str).map(str::to_string);
            skill_activations.push(TranscriptSkillActivation { skill_name: skill_name.clone(), skill_args });
        }
    }
    Some(TranscriptUserOrigin::User {
        client_metadata: if client_metadata.is_empty() { None } else { Some(client_metadata) },
        skill_activations: if skill_activations.is_empty() { None } else { Some(skill_activations) },
    })
}

fn transcript_user_origin_value(origin: &TranscriptUserOrigin) -> Value {
    match origin {
        TranscriptUserOrigin::User { client_metadata, skill_activations } => {
            let mut object = serde_json::Map::new();
            object.insert("kind".into(), Value::String("user".into()));
            if let Some(metadata) = client_metadata {
                object.insert("clientMetadata".into(), Value::Array(metadata.clone()));
            }
            if let Some(activations) = skill_activations {
                let values: Vec<Value> = activations
                    .iter()
                    .map(|activation| {
                        let mut item = serde_json::Map::new();
                        item.insert("skillName".into(), Value::String(activation.skill_name.clone()));
                        if let Some(args) = &activation.skill_args {
                            item.insert("skillArgs".into(), Value::String(args.clone()));
                        }
                        Value::Object(item)
                    })
                    .collect();
                object.insert("skillActivations".into(), Value::Array(values));
            }
            Value::Object(object)
        }
        TranscriptUserOrigin::SkillActivation { trigger, skill_name, skill_args, client_metadata } => {
            let mut object = serde_json::Map::new();
            object.insert("kind".into(), Value::String("skill_activation".into()));
            object.insert("trigger".into(), Value::String((*trigger).to_string()));
            object.insert("skillName".into(), Value::String(skill_name.clone()));
            if let Some(args) = skill_args {
                object.insert("skillArgs".into(), Value::String(args.clone()));
            }
            if let Some(metadata) = client_metadata {
                object.insert("clientMetadata".into(), Value::Array(metadata.clone()));
            }
            Value::Object(object)
        }
    }
}

pub fn project_transcript_user_turn_origin(origin: Option<&Value>) -> TurnOrigin {
    let projected = project_transcript_user_origin(origin).unwrap_or(TranscriptUserOrigin::User {
        client_metadata: None,
        skill_activations: None,
    });
    TurnOrigin::User { payload: Some(transcript_user_origin_value(&projected)) }
}

pub fn map_turn_origin(origin: Option<&Value>) -> TurnOrigin {
    let candidate_payload = origin.cloned();
    match kind_str(origin) {
        Some("user") => project_transcript_user_turn_origin(origin),
        Some("cron_job") | Some("cron_missed") => TurnOrigin::Cron {
            task_id: field(origin, "jobId").and_then(Value::as_str).map(str::to_string),
            payload: candidate_payload,
        },
        Some("task") | Some("background_task") => match field(origin, "taskId").and_then(Value::as_str) {
            Some(task_id) => TurnOrigin::Task {
                task_id: task_id.to_string(),
                payload: candidate_payload,
            },
            None => TurnOrigin::Other { payload: candidate_payload },
        },
        Some("hook_result") => TurnOrigin::Hook { payload: candidate_payload },
        Some("compaction_summary") => TurnOrigin::Compaction { payload: candidate_payload },
        Some("shell_command") => TurnOrigin::User { payload: candidate_payload },
        _ => TurnOrigin::Other { payload: candidate_payload },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::transcript::src::model::frame::TranscriptUserOrigin;

    fn origin(value: Value) -> Value { value }

    #[test]
    fn classify_handles_every_origin_kind() {
        assert_eq!(classify_user_origin(None), UserOriginClass::User);
        assert_eq!(classify_user_origin(Some(&json!({ "kind": "user" }))), UserOriginClass::User);
        assert_eq!(classify_user_origin(Some(&json!(42))), UserOriginClass::User);
        assert_eq!(classify_user_origin(Some(&json!({ "kind": 5 }))), UserOriginClass::Other);
        assert_eq!(
            classify_user_origin(Some(&json!({ "kind": "system_trigger", "name": "goal_continuation" }))),
            UserOriginClass::OpeningTrigger
        );
        assert_eq!(
            classify_user_origin(Some(&json!({ "kind": "system_trigger", "name": "other" }))),
            UserOriginClass::Hidden
        );
        assert_eq!(classify_user_origin(Some(&json!({ "kind": "retry" }))), UserOriginClass::Hidden);
        assert_eq!(
            classify_user_origin(Some(&json!({ "kind": "skill_activation", "trigger": "user-slash" }))),
            UserOriginClass::Slash
        );
        assert_eq!(
            classify_user_origin(Some(&json!({ "kind": "skill_activation", "trigger": "auto" }))),
            UserOriginClass::Marker
        );
        assert_eq!(classify_user_origin(Some(&json!({ "kind": "compaction_summary" }))), UserOriginClass::Marker);
        assert_eq!(classify_user_origin(Some(&json!({ "kind": "background_task" }))), UserOriginClass::Task);
        assert_eq!(classify_user_origin(Some(&json!({ "kind": "mystery" }))), UserOriginClass::Other);
    }

    #[test]
    fn visibility_and_undo_anchor_rules() {
        assert!(!is_visible_turn_origin(Some(&json!({ "kind": "injection" }))));
        assert!(is_visible_turn_origin(Some(&json!({ "kind": "system_trigger", "name": "subagent" }))));
        assert!(!is_visible_turn_origin(Some(&json!({ "kind": "system_trigger", "name": "x" }))));
        assert!(is_visible_turn_origin(Some(&json!({ "kind": "skill_activation", "trigger": "user-slash" }))));
        assert!(!is_visible_turn_origin(Some(&json!({ "kind": "skill_activation" }))));
        assert!(is_visible_turn_origin(Some(&json!({ "kind": "background_task" }))));
        assert!(is_visible_turn_origin(None));
        assert!(is_undo_anchor_turn_origin(None));
        assert!(is_undo_anchor_turn_origin(Some(&json!({ "kind": "user" }))));
        assert!(is_undo_anchor_turn_origin(Some(&json!({ "kind": "plugin_command", "trigger": "user-slash" }))));
        assert!(!is_undo_anchor_turn_origin(Some(&json!({ "kind": "plugin_command", "trigger": "auto" }))));
    }

    #[test]
    fn projection_keeps_metadata_and_skill_activations() {
        let source = origin(json!({
            "kind": "user",
            "clientMetadata": [{ "a": 1 }, null, 3, [1]],
            "skillActivations": [{ "skillName": "foo", "skillArgs": "bar" }, { "skillName": 1 }, null]
        }));
        let projected = project_transcript_user_origin(Some(&source)).unwrap();
        assert_eq!(
            projected,
            TranscriptUserOrigin::User {
                client_metadata: Some(vec![json!({ "a": 1 })]),
                skill_activations: Some(vec![TranscriptSkillActivation {
                    skill_name: "foo".into(),
                    skill_args: Some("bar".into())
                }])
            }
        );
        assert_eq!(
            project_transcript_user_origin(Some(&json!({ "kind": "user" }))).unwrap(),
            TranscriptUserOrigin::User { client_metadata: None, skill_activations: None }
        );
        assert!(project_transcript_user_origin(Some(&json!({ "kind": "skill_activation", "trigger": "auto" }))).is_none());
        assert!(project_transcript_user_origin(Some(&json!({ "kind": "skill_activation", "trigger": "user-slash", "skillName": "" }))).is_none());
        let slash = project_transcript_user_origin(Some(&json!({
            "kind": "skill_activation", "trigger": "user-slash", "skillName": "foo", "skillArgs": "  x"
        }))).unwrap();
        assert_eq!(
            slash,
            TranscriptUserOrigin::SkillActivation {
                trigger: "user-slash",
                skill_name: "foo".into(),
                skill_args: Some("  x".into()),
                client_metadata: None
            }
        );
    }

    #[test]
    fn map_turn_origin_covers_cases_and_payloads() {
        match map_turn_origin(Some(&json!({ "kind": "cron_job", "jobId": "job1" }))) {
            TurnOrigin::Cron { task_id, payload } => {
                assert_eq!(task_id.as_deref(), Some("job1"));
                assert_eq!(payload, Some(json!({ "kind": "cron_job", "jobId": "job1" })));
            }
            other => panic!("unexpected {other:?}"),
        }
        match map_turn_origin(Some(&json!({ "kind": "task", "taskId": "t1" }))) {
            TurnOrigin::Task { task_id, .. } => assert_eq!(task_id, "t1"),
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(map_turn_origin(Some(&json!({ "kind": "task" }))), TurnOrigin::Other { .. }));
        assert!(matches!(map_turn_origin(Some(&json!({ "kind": "hook_result" }))), TurnOrigin::Hook { .. }));
        assert!(matches!(map_turn_origin(Some(&json!({ "kind": "compaction_summary" }))), TurnOrigin::Compaction { .. }));
        match map_turn_origin(Some(&json!({ "kind": "shell_command" }))) {
            TurnOrigin::User { payload } => assert_eq!(payload, Some(json!({ "kind": "shell_command" }))),
            other => panic!("unexpected {other:?}"),
        }
        match map_turn_origin(Some(&json!({ "kind": "user" }))) {
            TurnOrigin::User { payload } => assert_eq!(payload, Some(json!({ "kind": "user" }))),
            other => panic!("unexpected {other:?}"),
        }
        match map_turn_origin(Some(&json!({ "kind": "weird" }))) {
            TurnOrigin::Other { payload } => assert_eq!(payload, Some(json!({ "kind": "weird" }))),
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(map_turn_origin(None), TurnOrigin::Other { payload: None }));
    }
}
