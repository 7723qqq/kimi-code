//! Port of `packages/transcript/src/history/foldPrompts.ts` (282 lines).
//! Complete port of the prompt-facts fold projector, preserving JS Map
//! insertion order, undo-anchor semantics, and ISO timestamp conversion.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::transcript::src::contract::promptContent::{
    project_prompt_content_parts, prompt_content_input_from_value, PromptContentInputPart,
    PromptContentPart, PromptContentSource,
};
use crate::packages::transcript::src::history::groupTurns::{
    annotate_bundled_skill_value_parts, is_skill_activation_part, BundledSkillActivation,
};
use crate::packages::transcript::src::model::prompt::{TranscriptPrompt, TranscriptPromptStatus};
use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "packages/transcript/src/history/foldPrompts.ts";
pub const TS_LINES: usize = 282;

pub const TS_FUNCTIONS: &[&str] = &["foldPromptFacts", "createPromptFactsProjector"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("PromptFactsProjector", "interface"),
    ("foldPromptFacts", "function"),
    ("createPromptFactsProjector", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UndoAnchor {
    pub order: u64,
    pub promptId: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingPrompt {
    pub order: u64,
    pub origin: Option<Value>,
    pub input: Value,
    pub createdAt: Option<String>,
}

fn ordered_get<'a, T>(entries: &'a [(String, T)], key: &str) -> Option<&'a T> {
    entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn ordered_get_mut<'a, T>(entries: &'a mut [(String, T)], key: &str) -> Option<&'a mut T> {
    entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn ordered_set<T>(entries: &mut Vec<(String, T)>, key: &str, value: T) {
    if let Some(existing) = ordered_get_mut(entries, key) {
        *existing = value;
    } else {
        entries.push((key.to_string(), value));
    }
}

fn ordered_remove<T>(entries: &mut Vec<(String, T)>, key: &str) {
    if let Some(index) = entries.iter().position(|(k, _)| k == key) {
        entries.remove(index);
    }
}

#[derive(Clone, Debug, Default)]
pub struct PromptFactsProjector {
    prompts: Vec<(String, TranscriptPrompt)>,
    created_order: Vec<(String, u64)>,
    undo_anchors: Vec<UndoAnchor>,
    pending_prompts: Vec<(String, PendingPrompt)>,
    undo_anchor_floor: usize,
    order: u64,
}

impl PromptFactsProjector {
    fn upsert(&mut self, prompt: TranscriptPrompt, create_order: Option<u64>) {
        let prompt_id = prompt.prompt_id.clone();
        if let Some(create_order) = create_order {
            ordered_remove(&mut self.pending_prompts, &prompt_id);
            ordered_set(&mut self.created_order, &prompt_id, create_order);
        }
        ordered_set(&mut self.prompts, &prompt_id, prompt);
    }

    fn create_turn_prompt(&mut self, prompt_id: &str, pending: PendingPrompt) {
        if ordered_get(&self.prompts, prompt_id).is_some() {
            return;
        }
        let content = prompt_content_of(&pending.input, pending.origin.as_ref());
        let client_metadata = client_metadata_of(pending.origin.as_ref());
        self.upsert(
            TranscriptPrompt {
                prompt_id: prompt_id.to_string(),
                status: TranscriptPromptStatus::Running,
                user_message_id: Some(prompt_id.to_string()),
                content: content,
                client_metadata,
                created_at: pending.createdAt.unwrap_or_default(),
                finished_at: None,
                steered_at: None,
            },
            Some(pending.order),
        );
    }

    pub fn add(&mut self, record: &Value) {
        self.order += 1;
        let record_type = record.get("type").and_then(Value::as_str).unwrap_or("");
        match record_type {
            "turn.prompt" => {
                let origin = origin_of(record);
                let Some(prompt_id) = non_empty_str(record.get("promptId")) else {
                    return;
                };
                if origin_kind(origin.as_ref()) != "user" {
                    return;
                }
                if ordered_get(&self.prompts, prompt_id).is_some()
                    || ordered_get(&self.pending_prompts, prompt_id).is_some()
                {
                    return;
                }
                let pending = PendingPrompt {
                    order: self.order,
                    input: record.get("input").cloned().unwrap_or(Value::Null),
                    createdAt: record_time_iso(record),
                    origin,
                };
                ordered_set(&mut self.pending_prompts, prompt_id, pending);
            }
            "prompt.completed" => {
                let Some(prompt_id) = non_empty_str(record.get("promptId")) else {
                    return;
                };
                let status = match record.get("reason").and_then(Value::as_str) {
                    Some("failed") => TranscriptPromptStatus::Failed,
                    Some("blocked") => TranscriptPromptStatus::Blocked,
                    _ => TranscriptPromptStatus::Completed,
                };
                let finished_at = record_time_iso(record);
                if let Some(prev) = ordered_get(&self.prompts, prompt_id).cloned() {
                    let prompt = TranscriptPrompt {
                        status,
                        finished_at: finished_at.or(prev.finished_at),
                        ..prev
                    };
                    self.upsert(prompt, None);
                } else {
                    self.upsert(
                        TranscriptPrompt {
                            prompt_id: prompt_id.to_string(),
                            status,
                            user_message_id: None,
                            content: None,
                            client_metadata: None,
                            created_at: finished_at.clone().unwrap_or_default(),
                            finished_at,
                            steered_at: None,
                        },
                        Some(self.order),
                    );
                }
            }
            "prompt.aborted" => {
                let Some(prompt_id) = non_empty_str(record.get("promptId")) else {
                    return;
                };
                let aborted_at = record_time_iso(record);
                if let Some(prev) = ordered_get(&self.prompts, prompt_id).cloned() {
                    let prompt = TranscriptPrompt {
                        status: TranscriptPromptStatus::Aborted,
                        finished_at: aborted_at.or(prev.finished_at),
                        ..prev
                    };
                    self.upsert(prompt, None);
                } else {
                    self.upsert(
                        TranscriptPrompt {
                            prompt_id: prompt_id.to_string(),
                            status: TranscriptPromptStatus::Aborted,
                            user_message_id: None,
                            content: None,
                            client_metadata: None,
                            created_at: aborted_at.clone().unwrap_or_default(),
                            finished_at: aborted_at,
                            steered_at: None,
                        },
                        Some(self.order),
                    );
                }
            }
            "prompt.steered" => {
                let Some(steered_at) = record_time_iso(record) else {
                    return;
                };
                if let Some(active_prompt_id) = non_empty_str(record.get("activePromptId")) {
                    let prev = ordered_get(&self.prompts, active_prompt_id).cloned();
                    match prev {
                        Some(prev) => {
                            let prompt = TranscriptPrompt {
                                steered_at: Some(steered_at.clone()),
                                ..prev
                            };
                            self.upsert(prompt, None);
                        }
                        None => {
                            let content = prompt_content_of(
                                record.get("content").unwrap_or(&Value::Null),
                                None,
                            );
                            self.upsert(
                                TranscriptPrompt {
                                    prompt_id: active_prompt_id.to_string(),
                                    status: TranscriptPromptStatus::Running,
                                    user_message_id: None,
                                    content,
                                    client_metadata: None,
                                    created_at: steered_at.clone(),
                                    finished_at: None,
                                    steered_at: Some(steered_at.clone()),
                                },
                                Some(self.order),
                            );
                        }
                    }
                }
                let Some(prompt_ids) = record.get("promptIds").and_then(Value::as_array) else {
                    return;
                };
                for prompt_id in prompt_ids {
                    let Some(prompt_id) = non_empty_str(Some(prompt_id)) else {
                        continue;
                    };
                    let prev = ordered_get(&self.prompts, prompt_id).cloned();
                    match prev {
                        Some(prev) => {
                            let prompt = TranscriptPrompt {
                                status: TranscriptPromptStatus::Completed,
                                finished_at: Some(steered_at.clone()),
                                steered_at: Some(steered_at.clone()),
                                ..prev
                            };
                            self.upsert(prompt, None);
                        }
                        None => {
                            self.upsert(
                                TranscriptPrompt {
                                    prompt_id: prompt_id.to_string(),
                                    status: TranscriptPromptStatus::Completed,
                                    user_message_id: None,
                                    content: None,
                                    client_metadata: None,
                                    created_at: steered_at.clone(),
                                    finished_at: Some(steered_at.clone()),
                                    steered_at: Some(steered_at.clone()),
                                },
                                Some(self.order),
                            );
                        }
                    }
                }
            }
            "context.append_message" => {
                let Some(message) = read_user_message(record) else {
                    return;
                };
                if message.undo_anchor {
                    self.undo_anchors.push(UndoAnchor {
                        order: self.order,
                        promptId: message.id.clone(),
                    });
                }
                if let Some(id) = message.id {
                    if let Some(pending) = ordered_get(&self.pending_prompts, &id).cloned() {
                        self.create_turn_prompt(&id, pending);
                    }
                }
            }
            "context.undo" => {
                let Some(count) = record.get("count").and_then(Value::as_f64) else {
                    return;
                };
                const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
                if !count.is_finite()
                    || count.fract() != 0.0
                    || count.abs() > MAX_SAFE_INTEGER
                    || count <= 0.0
                {
                    return;
                }
                let count = count as u64;
                let mut removed_from: Option<u64> = None;
                let mut removed_ids: Vec<String> = Vec::new();
                let mut i = 0u64;
                while i < count && self.undo_anchors.len() > self.undo_anchor_floor {
                    let Some(anchor) = self.undo_anchors.pop() else {
                        i += 1;
                        continue;
                    };
                    if removed_from.map_or(true, |current| anchor.order < current) {
                        removed_from = Some(anchor.order);
                    }
                    if let Some(prompt_id) = anchor.promptId {
                        if !removed_ids.contains(&prompt_id) {
                            removed_ids.push(prompt_id);
                        }
                    }
                    i += 1;
                }
                let Some(removed_from) = removed_from else {
                    return;
                };
                let doomed: Vec<String> = self
                    .created_order
                    .iter()
                    .filter(|(prompt_id, created)| {
                        !(*created < removed_from && !removed_ids.contains(prompt_id))
                    })
                    .map(|(prompt_id, _)| prompt_id.clone())
                    .collect();
                for prompt_id in doomed {
                    ordered_remove(&mut self.prompts, &prompt_id);
                    ordered_remove(&mut self.created_order, &prompt_id);
                }
            }
            "context.clear" => {
                self.undo_anchor_floor = self.undo_anchors.len();
            }
            _ => {}
        }
    }

    pub fn result(&self) -> Vec<TranscriptPrompt> {
        self.prompts.iter().map(|(_, prompt)| prompt.clone()).collect()
    }
}

pub fn fold_prompt_facts(records: &[Value]) -> Vec<TranscriptPrompt> {
    let mut projector = create_prompt_facts_projector();
    for record in records {
        projector.add(record);
    }
    projector.result()
}

pub fn create_prompt_facts_projector() -> PromptFactsProjector {
    PromptFactsProjector::default()
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn origin_of(record: &Value) -> Option<Value> {
    match record.get("origin") {
        Some(value @ Value::Object(_)) => Some(value.clone()),
        _ => None,
    }
}

fn origin_kind(origin: Option<&Value>) -> &str {
    origin
        .and_then(|origin| origin.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("user")
}

struct ReadUserMessage {
    id: Option<String>,
    undo_anchor: bool,
}

fn read_user_message(record: &Value) -> Option<ReadUserMessage> {
    let message = match record.get("message") {
        Some(value @ Value::Object(_)) => value,
        _ => return None,
    };
    if message.get("role").and_then(Value::as_str) != Some("user") {
        return None;
    }
    let id = non_empty_str(message.get("id")).map(str::to_string);
    let origin = message.get("origin");
    let origin_object = origin.and_then(Value::as_object);
    if origin_object
        .and_then(|origin| origin.get("inTurn"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Some(ReadUserMessage { id, undo_anchor: false });
    }
    let kind = origin_object.and_then(|origin| origin.get("kind"));
    let kind = match kind {
        None | Some(Value::Null) => None,
        Some(Value::String(kind)) => Some(kind.as_str()),
        Some(_) => Some(""),
    };
    let undo_anchor = match kind {
        None | Some("user") => true,
        Some(kind) => {
            (kind == "skill_activation" || kind == "plugin_command")
                && origin_object
                    .and_then(|origin| origin.get("trigger"))
                    .and_then(Value::as_str)
                    == Some("user-slash")
        }
    };
    Some(ReadUserMessage { id, undo_anchor })
}

fn client_metadata_of(origin: Option<&Value>) -> Option<Vec<Value>> {
    let metadata = origin?
        .get("clientMetadata")?
        .as_array()?;
    let filtered: Vec<Value> = metadata
        .iter()
        .filter(|entry| entry.is_object())
        .cloned()
        .collect();
    if filtered.is_empty() {
        None
    } else {
        Some(filtered)
    }
}

fn skill_activations_of(origin: Option<&Value>) -> Vec<BundledSkillActivation> {
    if origin_kind(origin) != "user" {
        return Vec::new();
    }
    let Some(activations) = origin
        .and_then(|origin| origin.get("skillActivations"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let field = |value: &Value, key: &str| -> Option<String> {
        value.get(key).and_then(Value::as_str).map(str::to_string)
    };
    activations
        .iter()
        .filter_map(|activation| {
            let activation_id = field(activation, "activationId")?;
            let skill_name = field(activation, "skillName")?;
            Some(BundledSkillActivation {
                activationId: activation_id,
                skillName: skill_name,
                skillArgs: field(activation, "skillArgs").unwrap_or_default(),
                skillType: field(activation, "skillType").unwrap_or_default(),
                skillPath: field(activation, "skillPath").unwrap_or_default(),
                skillSource: field(activation, "skillSource").unwrap_or_default(),
            })
        })
        .collect()
}

pub fn prompt_content_part_to_value(part: &PromptContentPart) -> Value {
    let mut object = Map::new();
    match part {
        PromptContentPart::Text { text } => {
            object.insert("type".into(), Value::String("text".into()));
            object.insert("text".into(), Value::String(text.clone()));
        }
        PromptContentPart::Image { source, name } => {
            object.insert("type".into(), Value::String("image".into()));
            object.insert("source".into(), source_to_value(source));
            if let Some(name) = name {
                object.insert("name".into(), Value::String(name.clone()));
            }
        }
        PromptContentPart::Video { source, name } => {
            object.insert("type".into(), Value::String("video".into()));
            object.insert("source".into(), source_to_value(source));
            if let Some(name) = name {
                object.insert("name".into(), Value::String(name.clone()));
            }
        }
    }
    Value::Object(object)
}

fn source_to_value(source: &PromptContentSource) -> Value {
    let mut object = Map::new();
    match source {
        PromptContentSource::Url { url, id } => {
            object.insert("kind".into(), Value::String("url".into()));
            object.insert("url".into(), Value::String(url.clone()));
            if let Some(id) = id {
                object.insert("id".into(), Value::String(id.clone()));
            }
        }
        PromptContentSource::Base64 { media_type, data } => {
            object.insert("kind".into(), Value::String("base64".into()));
            object.insert("media_type".into(), Value::String(media_type.clone()));
            object.insert("data".into(), Value::String(data.clone()));
        }
        PromptContentSource::SessionMedia { file_id } => {
            object.insert("kind".into(), Value::String("session_media".into()));
            object.insert("file_id".into(), Value::String(file_id.clone()));
        }
    }
    Value::Object(object)
}

fn prompt_content_of(input: &Value, origin: Option<&Value>) -> Option<Value> {
    let Some(input) = input.as_array() else {
        return Some(Value::Array(Vec::new()));
    };
    let parts: Vec<Value> = input
        .iter()
        .filter(|part| {
            part.is_object() && part.get("type").and_then(Value::as_str).is_some()
        })
        .cloned()
        .collect();
    let activations = skill_activations_of(origin);
    let annotated = annotate_bundled_skill_value_parts(&parts, &activations);
    let filtered: Vec<Value> = annotated
        .iter()
        .filter(|part| !is_skill_activation_part(part))
        .cloned()
        .collect();
    // Non-string `type` values are filtered out in TS; `filter` above only
    // requires object presence, so re-check the string type exactly.
    let valid: Vec<PromptContentInputPart> = filtered
        .iter()
        .filter_map(prompt_content_input_from_value)
        .collect();
    let projected = project_prompt_content_parts(&valid);
    Some(Value::Array(projected.iter().map(prompt_content_part_to_value).collect()))
}

fn record_time_iso(record: &Value) -> Option<String> {
    match record.get("time") {
        Some(Value::Number(number)) => {
            number.as_f64().filter(|n| n.is_finite()).map(js_date_to_iso)
        }
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

/// ECMAScript `new Date(time).toISOString()` for a finite TimeClip input.
fn js_date_to_iso(time: f64) -> String {
    const MAX_TIME: f64 = 8_640_000_000_000_000.0;
    let clipped = if !time.is_finite() || time.abs() > MAX_TIME {
        0.0
    } else {
        time.trunc()
    };
    let ms_total = clipped as i64;
    let days = ms_total.div_euclid(86_400_000);
    let ms_of_day = ms_total.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = ms_of_day / 3_600_000;
    let minute = (ms_of_day / 60_000) % 60;
    let second = (ms_of_day / 1_000) % 60;
    let millis = ms_of_day % 1_000;
    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else if year < 0 {
        format!("-{:06}", -year)
    } else {
        format!("+{year:06}")
    };
    format!(
        "{year_text}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::transcript::src::model::prompt::TranscriptPromptStatus;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn folds_turn_prompt_append_and_completion() {
        let records = vec![
            json!({"type":"turn.prompt","promptId":"p1","origin":{"kind":"user","clientMetadata":[{"a":1},"skip"]},"input":[{"type":"text","text":"hi"},{"type":"image_url","imageUrl":{"url":"data:image/png;base64,AA","name":"a.png"}}],"time":0}),
            json!({"type":"context.append_message","message":{"id":"p1","role":"user"}}),
            json!({"type":"prompt.completed","promptId":"p1","time":"2024-01-01T00:00:00.000Z"}),
        ];
        let prompts = fold_prompt_facts(&records);
        assert_eq!(prompts.len(), 1);
        let p = &prompts[0];
        assert_eq!(p.prompt_id, "p1");
        assert_eq!(p.status, TranscriptPromptStatus::Completed);
        assert_eq!(p.user_message_id.as_deref(), Some("p1"));
        assert_eq!(p.created_at, "1970-01-01T00:00:00.000Z");
        assert_eq!(p.finished_at.as_deref(), Some("2024-01-01T00:00:00.000Z"));
        assert_eq!(p.client_metadata.as_ref().unwrap(), &vec![json!({"a":1})]);
        let content = p.content.as_ref().unwrap().as_array().unwrap();
        assert_eq!(content[0], json!({"type":"text","text":"hi"}));
        assert_eq!(content[1], json!({"type":"image","source":{"kind":"base64","media_type":"image/png","data":"AA"},"name":"a.png"}));
    }

    #[core::prelude::v1::test]
    fn status_updates_create_missing_and_preserve_finished_at() {
        let records = vec![
            json!({"type":"prompt.completed","promptId":"p1","reason":"failed","time":1000}),
            json!({"type":"prompt.aborted","promptId":"p1","time":"later"}),
            json!({"type":"prompt.aborted","promptId":"p2","time":2000}),
            json!({"type":"prompt.completed","promptId":"p1","reason":"other"}),
        ];
        let prompts = fold_prompt_facts(&records);
        assert_eq!(prompts[0].prompt_id, "p1");
        assert_eq!(prompts[0].status, TranscriptPromptStatus::Completed);
        assert_eq!(prompts[0].finished_at.as_deref(), Some("later"));
        assert_eq!(prompts[1].prompt_id, "p2");
        assert_eq!(prompts[1].status, TranscriptPromptStatus::Aborted);
        assert_eq!(prompts[1].created_at, "1970-01-01T00:00:02.000Z");
    }

    #[core::prelude::v1::test]
    fn steered_updates_active_and_prompt_ids() {
        let records = vec![
            json!({"type":"prompt.completed","promptId":"old","time":"t0"}),
            json!({"type":"prompt.steered","time":"t1","activePromptId":"active","content":[{"type":"text","text":"steer"}],"promptIds":["old","new"]}),
            json!({"type":"prompt.steered","time":"t2"}),
        ];
        let prompts = fold_prompt_facts(&records);
        let statuses: Vec<(&str, &str)> = prompts.iter().map(|p| (p.prompt_id.as_str(), p.status.as_str())).collect();
        assert_eq!(statuses, vec![("old", "completed"), ("active", "running"), ("new", "completed")]);
        assert_eq!(prompts[0].finished_at.as_deref(), Some("t1"));
        assert_eq!(prompts[0].steered_at.as_deref(), Some("t1"));
        assert_eq!(prompts[1].steered_at.as_deref(), Some("t1"));
        assert_eq!(prompts[1].content, Some(json!([{"type":"text","text":"steer"}])));
        assert_eq!(prompts[2].created_at, "t1");
    }

    #[core::prelude::v1::test]
    fn undo_removes_anchors_and_created_prompts_with_floor() {
        let records = vec![
            json!({"type":"turn.prompt","promptId":"p1","origin":{"kind":"user"},"input":[{"type":"text","text":"1"}]}),
            json!({"type":"context.append_message","message":{"id":"p1","role":"user","origin":{"kind":"user"}}}),
            json!({"type":"turn.prompt","promptId":"p2","origin":{"kind":"user"},"input":[{"type":"text","text":"2"}]}),
            json!({"type":"context.append_message","message":{"id":"p2","role":"user","origin":{"kind":"user","inTurn":true}}}),
            json!({"type":"context.undo","count":1}),
        ];
        let prompts = fold_prompt_facts(&records);
        // Undo deletes prompts created at/after the popped anchor (p1), so the
        // later p2 (created after that anchor) is removed as well.
        assert_eq!(prompts.len(), 0);

        let records = vec![
            json!({"type":"turn.prompt","promptId":"p1","origin":{"kind":"user"},"input":[]}),
            json!({"type":"context.append_message","message":{"id":"p1","role":"user"}}),
            json!({"type":"context.clear"}),
            json!({"type":"turn.prompt","promptId":"p2","origin":{"kind":"user"},"input":[]}),
            json!({"type":"context.append_message","message":{"id":"p2","role":"user"}}),
            json!({"type":"context.undo","count":5}),
        ];
        let prompts = fold_prompt_facts(&records);
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].prompt_id, "p1");
        let invalid = fold_prompt_facts(&[
            json!({"type":"turn.prompt","promptId":"p1","origin":{"kind":"user"},"input":[]}),
            json!({"type":"context.append_message","message":{"id":"p1","role":"user"}}),
            json!({"type":"context.undo","count":0}),
            json!({"type":"context.undo","count":1.5}),
        ]);
        assert_eq!(invalid.len(), 1);
    }

    #[core::prelude::v1::test]
    fn skips_non_user_origins_and_annotates_bundled_skills() {
        let records = vec![
            json!({"type":"turn.prompt","promptId":"bot","origin":{"kind":"agent"},"input":[]}),
            json!({"type":"turn.prompt","promptId":"hook","origin":{"kind":"user"},"input":[{"type":"text","text":"a"}]}),
            json!({"type":"context.append_message","message":{"id":"hook","role":"user","origin":{"kind":"skill_activation","trigger":"user-slash"}}}),
            json!({"type":"turn.prompt","promptId":"p3","origin":{"kind":"user","skillActivations":[{"activationId":"a1","skillName":"s1"}]},"input":[{"type":"text","text":"cmd"},{"type":"text","text":"body","meta":{"source":"x"}},{"type":"image_url","imageUrl":{"url":"kimi-file://f1?x=1"}}]}),
            json!({"type":"context.append_message","message":{"id":"p3","role":"user"}}),
        ];
        let prompts = fold_prompt_facts(&records);
        let ids: Vec<&str> = prompts.iter().map(|p| p.prompt_id.as_str()).collect();
        assert_eq!(ids, vec!["hook", "p3"]);
        let content = prompts[1].content.as_ref().unwrap().as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0], json!({"type":"text","text":"body"}));
        assert_eq!(content[1], json!({"type":"image","source":{"kind":"session_media","file_id":"f1"}}));
        // First text was annotated as a skill activation part and filtered out.
    }

    #[core::prelude::v1::test]
    fn formats_js_dates() {
        assert_eq!(js_date_to_iso(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(js_date_to_iso(1_700_000_000_123.9), "2023-11-14T22:13:20.123Z");
        assert_eq!(js_date_to_iso(-1.0), "1969-12-31T23:59:59.999Z");
        assert_eq!(js_date_to_iso(-62_167_219_200_000.0), "0000-01-01T00:00:00.000Z");
        assert_eq!(js_date_to_iso(253_402_300_799_999.0), "9999-12-31T23:59:59.999Z");
        assert_eq!(js_date_to_iso(253_402_300_800_000.0), "+010000-01-01T00:00:00.000Z");
    }
}
