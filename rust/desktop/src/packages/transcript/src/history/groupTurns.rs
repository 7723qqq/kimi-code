//! Port of `packages/transcript/src/history/groupTurns.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/transcript/src/history/groupTurns.ts";
pub const TS_LINES: usize = 831;

pub const TS_FUNCTIONS: &[&str] = &["isUserPromptSubmitHookPart", "isSkillActivationPart", "annotateBundledSkillParts", "withoutUserPromptSubmitHookParts", "groupMessagesIntoSnapshot", "createHistoryMessageProjector"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HistoryTextPartMeta", "interface"),
    ("HistoryToolCall", "interface"),
    ("HistoryMessage", "interface"),
    ("HistoryProjectionOptions", "interface"),
    ("HistoryMessageProjector", "interface"),
    ("BundledSkillActivation", "interface"),
    ("HistoryMediaSource", "type"),
    ("NativeHistoryMediaSource", "type"),
    ("HistoryContentPart", "type"),
    ("isUserPromptSubmitHookPart", "function"),
    ("isSkillActivationPart", "function"),
    ("annotateBundledSkillParts", "function"),
    ("withoutUserPromptSubmitHookParts", "function"),
    ("groupMessagesIntoSnapshot", "function"),
    ("createHistoryMessageProjector", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryTextPartMeta {
    pub source: String,
    pub contentType: String,
    pub activationId: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryMessage {
    pub id: String,
    pub role: String,
    pub content: Vec<HistoryContentPart>,
    pub toolCalls: Vec<HistoryToolCall>,
    pub toolCallId: String,
    pub isError: bool,
    pub origin: Value,
    pub usage: Value,
    pub llmTiming: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnDraft {
    pub turnId: String,
    pub ordinal: f64,
    pub triggerPromptId: String,
    pub origin: Value,
    pub prompt: String,
    pub attachmentIds: Vec<String>,
    pub steps: Vec<StepDraft>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepDraft {
    pub stepId: String,
    pub ordinal: f64,
    pub frames: Vec<Value>,
    pub usage: Value,
    pub llmTiming: Value,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryProjectionOptions {
    pub taskOriginTurnTaskIds: Value,
    pub steeredContents: Value,
    pub steeredByMessageId: Value,
    pub turnPromptIds: Value,
}
pub type HistoryMessageProjector = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BundledSkillActivation {
    pub activationId: String,
    pub skillName: String,
    pub skillArgs: String,
    pub skillType: String,
    pub skillPath: String,
    pub skillSource: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OriginFileAttachment {
    pub name: String,
    pub mediaType: String,
    pub size: f64,
    pub path: String,
}
pub type HistoryMediaSource = Value;
pub type NativeHistoryMediaSource = Value;
pub type HistoryContentPart = Value;

pub const USER_PROMPT_SUBMIT_HOOK_SOURCE: &str = "user prompt submit hook";
pub const SKILL_ACTIVATION_PART_SOURCE: &str = "skill activation";

fn part_type(part: &Value) -> Option<&str> {
    part.get("type").and_then(Value::as_str)
}

fn part_meta_source(part: &Value) -> Option<&str> {
    part.get("meta")
        .and_then(|meta| meta.get("source"))
        .and_then(Value::as_str)
}

pub fn is_user_prompt_submit_hook_part(part: &Value) -> bool {
    part_type(part) == Some("text") && part_meta_source(part) == Some(USER_PROMPT_SUBMIT_HOOK_SOURCE)
}

pub fn is_skill_activation_part(part: &Value) -> bool {
    part_type(part) == Some("text") && part_meta_source(part) == Some(SKILL_ACTIVATION_PART_SOURCE)
}


pub fn annotate_bundled_skill_value_parts(
    content: &[Value],
    bundled_activations: &[BundledSkillActivation],
) -> Vec<Value> {
    if bundled_activations.is_empty() || content.iter().any(is_skill_activation_part) {
        return content.to_vec();
    }
    let mut index = 0usize;
    content
        .iter()
        .map(|part| {
            let activation = bundled_activations.get(index);
            let has_meta_source = part
                .get("meta")
                .and_then(|meta| if meta.is_object() { meta.get("source") } else { None })
                .is_some();
            if let Some(activation) = activation {
                if part_type(part) == Some("text") && !has_meta_source {
                    index += 1;
                    let mut annotated = part.clone();
                    if let Some(object) = annotated.as_object_mut() {
                        let mut meta = serde_json::Map::new();
                        meta.insert("source".into(), Value::String(SKILL_ACTIVATION_PART_SOURCE.to_string()));
                        meta.insert("activationId".into(), Value::String(activation.activationId.clone()));
                        object.insert("meta".into(), Value::Object(meta));
                    }
                    return annotated;
                }
            }
            part.clone()
        })
        .collect()
}

pub fn without_user_prompt_submit_hook_parts(content: &[Value]) -> Vec<Value> {
    if !content.iter().any(is_user_prompt_submit_hook_part) {
        return content.to_vec();
    }
    content.iter().filter(|part| !is_user_prompt_submit_hook_part(part)).cloned().collect()
}
