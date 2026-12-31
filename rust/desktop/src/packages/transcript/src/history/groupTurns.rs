//! Port of `packages/transcript/src/history/groupTurns.ts` (831 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::packages::transcript::src::contract::mediaRef::{
    daemon_file_ref_from_pairing_part, parse_daemon_file_ref, MediaRefPart, PairingMediaKind,
};
use crate::packages::transcript::src::contract::origin::{
    classify_user_origin, map_turn_origin, marker_user_origin, project_transcript_user_origin,
    UserOriginClass,
};
use crate::packages::transcript::src::model::attachment::{AttachmentSource, TranscriptAttachment};
use crate::packages::transcript::src::model::frame::{
    TextFrame, TextFrameRole, ThinkingFrame, ToolCallFrame, ToolFrameState, TranscriptFrame,
    TranscriptUserOrigin,
};
use crate::packages::transcript::src::model::item::{TranscriptItem, TranscriptMarker};
use crate::packages::transcript::src::model::turn::{
    StepState, StepTiming, StepUsage, TranscriptStep, TranscriptTurn, TurnOrigin, TurnState,
};
use crate::packages::transcript::src::ops::operation::AgentTranscriptSnapshot;
use crate::packages::transcript::src::projector::wireProjector::{
    HistoryScanOptions, WireMessageProjector,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/transcript/src/history/groupTurns.ts";
pub const TS_LINES: usize = 831;

pub const TS_FUNCTIONS: &[&str] = &[
    "isUserPromptSubmitHookPart",
    "isSkillActivationPart",
    "annotateBundledSkillParts",
    "withoutUserPromptSubmitHookParts",
    "groupMessagesIntoSnapshot",
    "createHistoryMessageProjector",
];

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

impl HistoryProjectionOptions {
    pub fn from_scan_options(scan: &HistoryScanOptions) -> Self {
        let task_ids = Value::Array(
            scan.taskOriginTurnTaskIds
                .iter()
                .map(|id| Value::String(id.clone()))
                .collect(),
        );
        let turn_prompt_ids = Value::Array(
            scan.turnPromptIds
                .iter()
                .map(|id| Value::String(id.clone()))
                .collect(),
        );
        let mut steered_contents = serde_json::Map::new();
        for (key, by_kind) in &scan.steeredContents {
            let mut kind_map = serde_json::Map::new();
            for (kind, count) in by_kind {
                kind_map.insert(kind.clone(), Value::Number((*count).into()));
            }
            steered_contents.insert(key.clone(), Value::Object(kind_map));
        }
        let mut steered_by_message_id = serde_json::Map::new();
        for (id, prompt_ids) in &scan.steeredByMessageId {
            steered_by_message_id.insert(
                id.clone(),
                Value::Array(prompt_ids.iter().map(|p| Value::String(p.clone())).collect()),
            );
        }
        Self {
            taskOriginTurnTaskIds: task_ids,
            steeredContents: Value::Object(steered_contents),
            steeredByMessageId: Value::Object(steered_by_message_id),
            turnPromptIds: turn_prompt_ids,
        }
    }
}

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

pub fn annotate_bundled_skill_parts(
    content: &[Value],
    bundled_activations: &[BundledSkillActivation],
) -> Vec<Value> {
    annotate_bundled_skill_value_parts(content, bundled_activations)
}

pub fn text_of(message: &HistoryMessage) -> String {
    text_of_parts(&message.content)
}

pub fn draft_to_turn_item(draft: &TurnDraft) -> TranscriptItem {
    let steps = draft
        .steps
        .iter()
        .map(|step| TranscriptStep {
            kind: "step",
            step_id: step.stepId.clone(),
            turn_id: draft.turnId.clone(),
            ordinal: step.ordinal,
            state: StepState::Completed,
            frames: Vec::new(),
            started_at: None,
            ended_at: None,
            usage: parse_step_usage(&step.usage),
            finish_reason: None,
            llm_timing: parse_step_timing(&step.llmTiming),
            retry: None,
            end_reason: None,
            end_message: None,
        })
        .collect();
    TranscriptItem::Turn(TranscriptTurn {
        kind: "turn",
        turn_id: draft.turnId.clone(),
        trigger_prompt_id: (!draft.triggerPromptId.is_empty()).then(|| draft.triggerPromptId.clone()),
        ordinal: draft.ordinal,
        state: TurnState::Completed,
        origin: map_turn_origin(origin_opt(&draft.origin)),
        prompt: (!draft.prompt.is_empty()).then(|| draft.prompt.clone()),
        attachment_ids: (!draft.attachmentIds.is_empty()).then(|| draft.attachmentIds.clone()),
        steps,
        started_at: None,
        ended_at: None,
        usage: None,
        duration_ms: None,
        error: None,
        wedged: None,
    })
}

pub fn current_turn_tool_frame<'a>(
    turn: Option<&'a TurnDraft>,
    tool_call_id: &str,
) -> Option<&'a Value> {
    let turn = turn?;
    for step in turn.steps.iter().rev() {
        for frame in step.frames.iter().rev() {
            if frame.get("kind").and_then(Value::as_str) == Some("tool")
                && frame.get("toolCallId").and_then(Value::as_str) == Some(tool_call_id)
            {
                return Some(frame);
            }
        }
    }
    None
}

pub fn replace_tool_frame(turn: &mut TurnDraft, tool_call_id: &str, patched: Value) -> bool {
    for step in turn.steps.iter_mut().rev() {
        for frame in step.frames.iter_mut().rev() {
            if frame.get("kind").and_then(Value::as_str) == Some("tool")
                && frame.get("toolCallId").and_then(Value::as_str) == Some(tool_call_id)
            {
                *frame = patched;
                return true;
            }
        }
    }
    false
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
                        meta.insert(
                            "source".into(),
                            Value::String(SKILL_ACTIVATION_PART_SOURCE.to_string()),
                        );
                        meta.insert(
                            "activationId".into(),
                            Value::String(activation.activationId.clone()),
                        );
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
    content
        .iter()
        .filter(|part| !is_user_prompt_submit_hook_part(part))
        .cloned()
        .collect()
}

const HOOK_WRAPPER_PREFIX: &str = "<hook_result hook_event=\"UserPromptSubmit\">\n";
const HOOK_WRAPPER_SUFFIX: &str = "\n</hook_result>";

fn user_prompt_submit_hook_marker_payload(part: &Value) -> Value {
    let raw = part.get("text").and_then(Value::as_str).unwrap_or("");
    let content = raw
        .strip_prefix(HOOK_WRAPPER_PREFIX)
        .and_then(|rest| rest.strip_suffix(HOOK_WRAPPER_SUFFIX))
        .unwrap_or(raw);
    json!({
        "hookEvent": "UserPromptSubmit",
        "content": content,
    })
}

fn origin_opt(origin: &Value) -> Option<&Value> {
    match origin {
        Value::Null => None,
        other => Some(other),
    }
}

fn origin_kind_str(origin: &Value) -> Option<&str> {
    origin.as_object()?.get("kind")?.as_str()
}

fn map_origin(message: &HistoryMessage) -> TurnOrigin {
    if origin_kind_str(&message.origin).is_none() {
        return TurnOrigin::User { payload: None };
    }
    map_turn_origin(origin_opt(&message.origin))
}

fn media_ref_part_from_value(part: &Value) -> MediaRefPart {
    MediaRefPart {
        r#type: part_type(part).unwrap_or("").to_string(),
        text: part.get("text").and_then(Value::as_str).map(str::to_string),
        image_url: part.get("image_url").cloned(),
        video_url: part.get("video_url").cloned(),
    }
}

fn pairing_kind_str(kind: PairingMediaKind) -> &'static str {
    match kind {
        PairingMediaKind::Image => "image",
        PairingMediaKind::Video => "video",
    }
}

fn text_of_parts(parts: &[Value]) -> String {
    let mut out = String::new();
    for part in parts {
        if part_type(part) == Some("text") {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                out.push_str(text);
            }
        }
    }
    out
}

fn tool_output_of(message: &HistoryMessage) -> Value {
    let mut output: Vec<Value> = Vec::new();
    let mut has_daemon_media = false;
    for part in &message.content {
        let ptype = part_type(part);
        if ptype == Some("text") && part.get("text").and_then(Value::as_str).is_some() {
            output.push(part.clone());
            continue;
        }
        if ptype == Some("image") || ptype == Some("video") {
            if part
                .get("source")
                .and_then(|s| s.get("kind"))
                .and_then(Value::as_str)
                == Some("session_media")
            {
                has_daemon_media = true;
                output.push(part.clone());
            }
            continue;
        }
        if let Some(r#ref) = daemon_file_ref_from_pairing_part(&media_ref_part_from_value(part)) {
            has_daemon_media = true;
            let mut item = serde_json::Map::new();
            item.insert("type".into(), Value::String(pairing_kind_str(r#ref.kind).to_string()));
            item.insert(
                "source".into(),
                json!({ "kind": "session_media", "file_id": r#ref.r#ref.file_id }),
            );
            if let Some(name) = r#ref.name {
                item.insert("name".into(), Value::String(name));
            }
            output.push(Value::Object(item));
            continue;
        }
        if ptype == Some("image_url") || ptype == Some("video_url") {
            if let Some(source) = part.get("source").and_then(Value::as_object) {
                if source.get("kind").and_then(Value::as_str) == Some("url") {
                    if let Some(url) = source.get("url").and_then(Value::as_str) {
                        if let Some(daemon_ref) = parse_daemon_file_ref(url) {
                            has_daemon_media = true;
                            let media_type = if ptype == Some("image_url") {
                                "image"
                            } else {
                                "video"
                            };
                            let mut item = serde_json::Map::new();
                            item.insert("type".into(), Value::String(media_type.to_string()));
                            item.insert(
                                "source".into(),
                                json!({ "kind": "session_media", "file_id": daemon_ref.file_id }),
                            );
                            if let Some(name) = part.get("name").and_then(Value::as_str) {
                                item.insert("name".into(), Value::String(name.to_string()));
                            }
                            output.push(Value::Object(item));
                        }
                    }
                }
            }
        }
    }
    if has_daemon_media {
        Value::Array(output)
    } else {
        Value::String(text_of_parts(&message.content))
    }
}

fn parse_arguments(raw: &Value) -> Option<Value> {
    match raw {
        Value::Null => None,
        Value::String(text) => {
            if text.is_empty() {
                None
            } else {
                Some(serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.clone())))
            }
        }
        other => Some(other.clone()),
    }
}

fn parse_step_usage(value: &Value) -> Option<StepUsage> {
    let obj = value.as_object()?;
    Some(StepUsage {
        input_other: obj.get("inputOther").and_then(Value::as_f64).unwrap_or(0.0),
        output: obj.get("output").and_then(Value::as_f64).unwrap_or(0.0),
        input_cache_read: obj.get("inputCacheRead").and_then(Value::as_f64).unwrap_or(0.0),
        input_cache_creation: obj
            .get("inputCacheCreation")
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
    })
}

fn parse_step_timing(value: &Value) -> Option<StepTiming> {
    let obj = value.as_object()?;
    Some(StepTiming {
        llm_first_token_latency_ms: obj.get("llmFirstTokenLatencyMs").and_then(Value::as_f64),
        llm_stream_duration_ms: obj.get("llmStreamDurationMs").and_then(Value::as_f64),
        llm_request_build_ms: obj.get("llmRequestBuildMs").and_then(Value::as_f64),
        llm_server_first_token_ms: obj.get("llmServerFirstTokenMs").and_then(Value::as_f64),
        llm_server_decode_ms: obj.get("llmServerDecodeMs").and_then(Value::as_f64),
        llm_client_consume_ms: obj.get("llmClientConsumeMs").and_then(Value::as_f64),
        llm_client_blocked_ms: obj.get("llmClientBlockedMs").and_then(Value::as_f64),
        llm_first_token_offset_ms: obj.get("llmFirstTokenOffsetMs").and_then(Value::as_f64),
        llm_last_token_offset_ms: obj.get("llmLastTokenOffsetMs").and_then(Value::as_f64),
        llm_window_on_frame_clock: obj.get("llmWindowOnFrameClock").and_then(Value::as_bool),
    })
}

fn notification_frame_text(text: &str) -> String {
    if !text.starts_with("<notification") {
        return text.to_string();
    }
    let Some(opening_end) = text.find('>') else {
        return text.to_string();
    };
    let Some(closing_start) = text.rfind("</notification>") else {
        return text.to_string();
    };
    if closing_start <= opening_end {
        return text.to_string();
    }
    let inner = &text[opening_end + 1..closing_start];
    let lines: Vec<&str> = inner.split('\n').collect();
    let mut header_end = 0usize;
    while header_end < lines.len() && lines[header_end].trim().is_empty() {
        header_end += 1;
    }
    let mut title = "";
    let mut body_start = header_end;
    if let Some(title_line) = lines.get(body_start) {
        if let Some(rest) = title_line.strip_prefix("Title: ") {
            title = rest;
            body_start += 1;
        }
    }
    if let Some(severity_line) = lines.get(body_start) {
        if severity_line.starts_with("Severity: ") {
            body_start += 1;
        }
    }
    let body_lines = &lines[body_start.min(lines.len())..];
    let child_start = body_lines.iter().position(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("<output-file")
            || trimmed.starts_with("<output-preview")
            || trimmed.starts_with("<answer")
    });
    let body = match child_start {
        Some(idx) => body_lines[..idx].join("\n"),
        None => body_lines.join("\n"),
    };
    let body = body.trim();
    if !title.is_empty() && !body.is_empty() {
        format!("{title}\n{body}")
    } else if !title.is_empty() {
        title.to_string()
    } else if !body.is_empty() {
        body.to_string()
    } else {
        text.to_string()
    }
}

fn trigger_prompt_id_of(message: &HistoryMessage) -> Option<String> {
    if message.id.is_empty() {
        return None;
    }
    let kind = origin_kind_str(&message.origin);
    if kind.is_none() || kind == Some("user") {
        return Some(message.id.clone());
    }
    let trigger = message
        .origin
        .as_object()
        .and_then(|o| o.get("trigger"))
        .and_then(Value::as_str);
    if matches!(kind, Some("skill_activation") | Some("plugin_command"))
        && trigger == Some("user-slash")
    {
        Some(message.id.clone())
    } else {
        None
    }
}

fn bundled_skill_activations(message: &HistoryMessage) -> Vec<BundledSkillActivation> {
    if origin_kind_str(&message.origin) != Some("user") {
        return Vec::new();
    }
    let Some(activations) = message
        .origin
        .as_object()
        .and_then(|o| o.get("skillActivations"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    activations
        .iter()
        .filter_map(|value| {
            let obj = value.as_object()?;
            let activation_id = obj.get("activationId")?.as_str()?.to_string();
            let skill_name = obj.get("skillName")?.as_str()?.to_string();
            Some(BundledSkillActivation {
                activationId: activation_id,
                skillName: skill_name,
                skillArgs: obj
                    .get("skillArgs")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                skillType: obj
                    .get("skillType")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                skillPath: obj
                    .get("skillPath")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                skillSource: obj
                    .get("skillSource")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

fn origin_file_attachments(message: &HistoryMessage) -> Vec<OriginFileAttachment> {
    let kind = origin_kind_str(&message.origin);
    if kind != Some("user") && kind != Some("skill_activation") {
        return Vec::new();
    }
    let Some(attachments) = message
        .origin
        .as_object()
        .and_then(|o| o.get("attachments"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    attachments
        .iter()
        .filter_map(|value| {
            let obj = value.as_object()?;
            Some(OriginFileAttachment {
                name: obj.get("name")?.as_str()?.to_string(),
                mediaType: obj.get("mediaType")?.as_str()?.to_string(),
                size: obj.get("size")?.as_f64()?,
                path: obj.get("path")?.as_str()?.to_string(),
            })
        })
        .collect()
}

fn parse_string_set_opt(value: &Value) -> Option<HashSet<String>> {
    let arr = value.as_array()?;
    Some(
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
    )
}

fn parse_steered_by_message_id(value: &Value) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if let Some(arr) = v.as_array() {
                    let ids: Vec<String> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                    out.push((k.clone(), ids));
                }
            }
        }
        Value::Array(entries) => {
            for entry in entries {
                if let Some(pair) = entry.as_array() {
                    if pair.len() == 2 {
                        if let (Some(k), Some(arr)) = (pair[0].as_str(), pair[1].as_array()) {
                            let ids: Vec<String> = arr
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect();
                            out.push((k.to_string(), ids));
                        }
                    }
                }
            }
        }
        _ => {}
    }
    out
}

fn parse_steered_contents(value: &Value) -> Vec<(String, Vec<(String, i64)>)> {
    let mut out = Vec::new();
    match value {
        Value::Object(map) => {
            for (key, by_kind_val) in map {
                let mut kinds = Vec::new();
                if let Some(kind_map) = by_kind_val.as_object() {
                    for (kind, count_val) in kind_map {
                        if let Some(count) = count_val.as_i64() {
                            kinds.push((kind.clone(), count));
                        }
                    }
                }
                out.push((key.clone(), kinds));
            }
        }
        Value::Array(entries) => {
            for entry in entries {
                if let Some(pair) = entry.as_array() {
                    if pair.len() == 2 {
                        if let (Some(key), Some(kind_entries)) =
                            (pair[0].as_str(), pair[1].as_array())
                        {
                            let mut kinds = Vec::new();
                            for ke in kind_entries {
                                if let Some(kp) = ke.as_array() {
                                    if kp.len() == 2 {
                                        if let (Some(kind), Some(count)) =
                                            (kp[0].as_str(), kp[1].as_i64())
                                        {
                                            kinds.push((kind.to_string(), count));
                                        }
                                    }
                                }
                            }
                            out.push((key.to_string(), kinds));
                        }
                    }
                }
            }
        }
        _ => {}
    }
    out
}

#[derive(Clone, Debug)]
struct InternalStepDraft {
    step_id: String,
    ordinal: f64,
    frames: Vec<TranscriptFrame>,
    usage: Option<StepUsage>,
    llm_timing: Option<StepTiming>,
}

#[derive(Clone, Debug)]
struct InternalTurnDraft {
    turn_id: String,
    ordinal: f64,
    trigger_prompt_id: Option<String>,
    origin: TurnOrigin,
    prompt: Option<String>,
    attachment_ids: Option<Vec<String>>,
    steps: Vec<InternalStepDraft>,
}

impl InternalTurnDraft {
    fn to_item(&self) -> TranscriptItem {
        let steps = self
            .steps
            .iter()
            .map(|step| TranscriptStep {
                kind: "step",
                step_id: step.step_id.clone(),
                turn_id: self.turn_id.clone(),
                ordinal: step.ordinal,
                state: StepState::Completed,
                frames: step.frames.clone(),
                started_at: None,
                ended_at: None,
                usage: step.usage.clone(),
                finish_reason: None,
                llm_timing: step.llm_timing.clone(),
                retry: None,
                end_reason: None,
                end_message: None,
            })
            .collect();
        TranscriptItem::Turn(TranscriptTurn {
            kind: "turn",
            turn_id: self.turn_id.clone(),
            trigger_prompt_id: self.trigger_prompt_id.clone(),
            ordinal: self.ordinal,
            state: TurnState::Completed,
            origin: self.origin.clone(),
            prompt: self.prompt.clone(),
            attachment_ids: self.attachment_ids.clone(),
            steps,
            started_at: None,
            ended_at: None,
            usage: None,
            duration_ms: None,
            error: None,
            wedged: None,
        })
    }
}

#[derive(Clone, Debug)]
struct PendingNotificationFrame {
    text: String,
    task_id: Option<String>,
    attachment_ids: Option<Vec<String>>,
    prompt_ids: Option<Vec<String>>,
    origin: Option<TranscriptUserOrigin>,
    steered: bool,
}

#[derive(Clone, Debug)]
struct OpeningInput {
    text: String,
    attachment_ids: Option<Vec<String>>,
}

pub struct HistoryMessageProjector {
    items: Vec<TranscriptItem>,
    turn_indices: HashMap<String, usize>,
    attachments: Vec<TranscriptAttachment>,
    steered_contents: HashMap<String, HashMap<String, i64>>,
    consumed_steered_contents: HashMap<String, HashMap<String, i64>>,
    steered_by_message_id: HashMap<String, Vec<String>>,
    consumed_steer_message_ids: HashSet<String>,
    task_origin_turn_task_ids: Option<HashSet<String>>,
    turn_prompt_ids: Option<HashSet<String>>,
    turn: Option<InternalTurnDraft>,
    pending_notification_frames: Vec<PendingNotificationFrame>,
    next_ordinal: f64,
    marker_count: usize,
    prev_non_task_role: Option<String>,
}

impl Default for HistoryMessageProjector {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryMessageProjector {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            turn_indices: HashMap::new(),
            attachments: Vec::new(),
            steered_contents: HashMap::new(),
            consumed_steered_contents: HashMap::new(),
            steered_by_message_id: HashMap::new(),
            consumed_steer_message_ids: HashSet::new(),
            task_origin_turn_task_ids: None,
            turn_prompt_ids: None,
            turn: None,
            pending_notification_frames: Vec::new(),
            next_ordinal: 0.0,
            marker_count: 0,
            prev_non_task_role: None,
        }
    }

    pub fn sync_options(&mut self, options: Option<&HistoryProjectionOptions>) {
        self.task_origin_turn_task_ids =
            options.and_then(|o| parse_string_set_opt(&o.taskOriginTurnTaskIds));
        self.turn_prompt_ids = options.and_then(|o| parse_string_set_opt(&o.turnPromptIds));

        self.steered_by_message_id.clear();
        if let Some(opts) = options {
            for (id, prompt_ids) in parse_steered_by_message_id(&opts.steeredByMessageId) {
                if !self.consumed_steer_message_ids.contains(&id) {
                    self.steered_by_message_id.insert(id, prompt_ids);
                }
            }
        }

        self.steered_contents.clear();
        if let Some(opts) = options {
            for (key, by_kind) in parse_steered_contents(&opts.steeredContents) {
                for (kind, total) in by_kind {
                    let consumed = self
                        .consumed_steered_contents
                        .get(&key)
                        .and_then(|m| m.get(&kind))
                        .copied()
                        .unwrap_or(0);
                    let remaining = total - consumed;
                    if remaining <= 0 {
                        continue;
                    }
                    self.steered_contents
                        .entry(key.clone())
                        .or_default()
                        .insert(kind, remaining);
                }
            }
        }
    }

    fn fold_turn_opening_input(&mut self, message: &HistoryMessage) -> OpeningInput {
        let mut ids: Vec<String> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        for part in &message.content {
            let ptype = part_type(part);
            if ptype == Some("text") {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    texts.push(text.to_string());
                }
                continue;
            }
            if matches!(ptype, Some("image") | Some("video") | Some("audio")) {
                let Some(source_val) = part.get("source") else {
                    continue;
                };
                if source_val.is_null() {
                    continue;
                }
                let kind = source_val.get("kind").and_then(Value::as_str);
                let media_type = if kind == Some("base64") {
                    source_val
                        .get("media_type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                } else {
                    format!("{}/*", ptype.unwrap_or(""))
                };
                let source = match kind {
                    Some("url") => source_val
                        .get("url")
                        .and_then(Value::as_str)
                        .map(|url| AttachmentSource::Url {
                            url: url.to_string(),
                        }),
                    Some("file") => source_val
                        .get("file_id")
                        .and_then(Value::as_str)
                        .map(|file_id| AttachmentSource::File {
                            file_id: file_id.to_string(),
                        }),
                    Some("session_media") => source_val
                        .get("file_id")
                        .and_then(Value::as_str)
                        .map(|file_id| AttachmentSource::SessionMedia {
                            file_id: file_id.to_string(),
                        }),
                    _ => None,
                };
                let attachment_id = format!("att_{}", self.attachments.len() + 1);
                let entity = TranscriptAttachment {
                    attachment_id: attachment_id.clone(),
                    media_type,
                    name: part.get("name").and_then(Value::as_str).map(str::to_string),
                    size: None,
                    source,
                    placeholder: None,
                };
                self.attachments.push(entity);
                ids.push(attachment_id);
                continue;
            }
            if ptype == Some("file") {
                if let Some(file_id) = part.get("file_id").and_then(Value::as_str) {
                    let attachment_id = format!("att_{}", self.attachments.len() + 1);
                    let entity = TranscriptAttachment {
                        attachment_id: attachment_id.clone(),
                        media_type: part
                            .get("media_type")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        name: part.get("name").and_then(Value::as_str).map(str::to_string),
                        size: part
                            .get("size")
                            .and_then(Value::as_i64)
                            .or_else(|| part.get("size").and_then(Value::as_f64).map(|n| n as i64)),
                        source: Some(AttachmentSource::File {
                            file_id: file_id.to_string(),
                        }),
                        placeholder: None,
                    };
                    self.attachments.push(entity);
                    ids.push(attachment_id);
                    continue;
                }
            }
            if let Some(r#ref) = daemon_file_ref_from_pairing_part(&media_ref_part_from_value(part))
            {
                let attachment_id = format!("att_{}", self.attachments.len() + 1);
                let entity = TranscriptAttachment {
                    attachment_id: attachment_id.clone(),
                    media_type: format!("{}/*", pairing_kind_str(r#ref.kind)),
                    name: r#ref.name,
                    size: None,
                    source: Some(AttachmentSource::SessionMedia {
                        file_id: r#ref.r#ref.file_id,
                    }),
                    placeholder: None,
                };
                self.attachments.push(entity);
                ids.push(attachment_id);
            }
        }
        for attachment in origin_file_attachments(message) {
            let attachment_id = format!("att_{}", self.attachments.len() + 1);
            let entity = TranscriptAttachment {
                attachment_id: attachment_id.clone(),
                media_type: attachment.mediaType,
                name: Some(attachment.name),
                size: Some(attachment.size as i64),
                source: None,
                placeholder: None,
            };
            self.attachments.push(entity);
            ids.push(attachment_id);
        }
        OpeningInput {
            text: texts.join(""),
            attachment_ids: if ids.is_empty() { None } else { Some(ids) },
        }
    }

    fn sync_turn_item(&mut self) {
        if let Some(draft) = &self.turn {
            if let Some(&index) = self.turn_indices.get(&draft.turn_id) {
                self.items[index] = draft.to_item();
            }
        }
    }

    fn ensure_turn(&mut self, origin: TurnOrigin) {
        if self.turn.is_none() {
            let ordinal = self.next_ordinal;
            self.next_ordinal += 1.0;
            let turn_id = format!("t{}", ordinal as i64);
            let draft = InternalTurnDraft {
                turn_id: turn_id.clone(),
                ordinal,
                trigger_prompt_id: None,
                origin,
                prompt: None,
                attachment_ids: None,
                steps: Vec::new(),
            };
            let idx = self.items.len();
            self.turn_indices.insert(turn_id, idx);
            self.items.push(draft.to_item());
            self.turn = Some(draft);
        }
    }

    fn start_turn(
        &mut self,
        origin: TurnOrigin,
        prompt: Option<String>,
        attachment_ids: Option<Vec<String>>,
        trigger_prompt_id: Option<String>,
    ) {
        self.flush_steered_leftovers();
        let ordinal = self.next_ordinal;
        self.next_ordinal += 1.0;
        self.pending_notification_frames.clear();
        let turn_id = format!("t{}", ordinal as i64);
        let draft = InternalTurnDraft {
            turn_id: turn_id.clone(),
            ordinal,
            trigger_prompt_id,
            origin,
            prompt,
            attachment_ids,
            steps: Vec::new(),
        };
        let idx = self.items.len();
        self.turn_indices.insert(turn_id, idx);
        self.items.push(draft.to_item());
        self.turn = Some(draft);
    }

    fn flush_steered_leftovers(&mut self) {
        let mut leftovers = Vec::new();
        let mut kept = Vec::new();
        for pending in self.pending_notification_frames.drain(..) {
            if pending.steered {
                leftovers.push(pending);
            } else {
                kept.push(pending);
            }
        }
        self.pending_notification_frames = kept;
        if leftovers.is_empty() {
            return;
        }
        for pending in leftovers {
            if self.turn.is_none() {
                self.start_turn(TurnOrigin::User { payload: None }, None, None, None);
            }
            if let Some(target_turn) = self.turn.as_mut() {
                if target_turn.steps.is_empty() {
                    let ordinal = target_turn.steps.len() as f64 + 1.0;
                    target_turn.steps.push(InternalStepDraft {
                        step_id: format!("{}.{}", target_turn.turn_id, ordinal as i64),
                        ordinal,
                        frames: Vec::new(),
                        usage: None,
                        llm_timing: None,
                    });
                }
                let last_step = target_turn.steps.last_mut().unwrap();
                let frame_id = format!("{}.f{}", last_step.step_id, last_step.frames.len() + 1);
                last_step.frames.push(TranscriptFrame::Text(TextFrame {
                    kind: "text",
                    role: TextFrameRole::User,
                    frame_id,
                    text: pending.text,
                    attachment_ids: pending.attachment_ids,
                    task_id: None,
                    prompt_ids: pending.prompt_ids,
                    origin: pending.origin,
                }));
            }
            self.sync_turn_item();
        }
    }

    fn push_marker(&mut self, marker: &str, payload: Option<Value>) {
        self.marker_count += 1;
        self.items.push(TranscriptItem::Marker(TranscriptMarker {
            kind: "marker",
            marker_id: format!("m{}", self.marker_count),
            marker: marker.to_string(),
            payload,
            at: None,
        }));
    }

    fn extract_bundled_skill_markers(&mut self, message: &HistoryMessage) -> HistoryMessage {
        let bundled = bundled_skill_activations(message);
        let annotated = annotate_bundled_skill_value_parts(&message.content, &bundled);
        let skill_parts: Vec<&Value> = annotated
            .iter()
            .filter(|p| is_skill_activation_part(p))
            .collect();
        for (index, activation) in bundled.iter().enumerate() {
            let text = skill_parts
                .get(index)
                .and_then(|block| {
                    if part_type(block) == Some("text") {
                        block.get("text").and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .unwrap_or("");
            let mut origin = serde_json::Map::new();
            origin.insert("kind".into(), Value::String("skill_activation".into()));
            origin.insert("trigger".into(), Value::String("user-slash".into()));
            origin.insert(
                "activationId".into(),
                Value::String(activation.activationId.clone()),
            );
            origin.insert("skillName".into(), Value::String(activation.skillName.clone()));
            if !activation.skillArgs.is_empty() {
                origin.insert("skillArgs".into(), Value::String(activation.skillArgs.clone()));
            }
            if !activation.skillType.is_empty() {
                origin.insert("skillType".into(), Value::String(activation.skillType.clone()));
            }
            if !activation.skillPath.is_empty() {
                origin.insert("skillPath".into(), Value::String(activation.skillPath.clone()));
            }
            if !activation.skillSource.is_empty() {
                origin.insert(
                    "skillSource".into(),
                    Value::String(activation.skillSource.clone()),
                );
            }
            self.push_marker(
                "skill",
                Some(json!({
                    "text": text,
                    "origin": Value::Object(origin),
                })),
            );
        }
        let filtered = annotated
            .into_iter()
            .filter(|part| !is_skill_activation_part(part))
            .collect();
        HistoryMessage {
            content: filtered,
            ..message.clone()
        }
    }

    pub fn add(&mut self, entry: &HistoryMessage) {
        let has_hook = entry.content.iter().any(is_user_prompt_submit_hook_part);
        let hook_parts: Vec<Value> = if has_hook {
            entry
                .content
                .iter()
                .filter(|p| is_user_prompt_submit_hook_part(p))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let message = if has_hook {
            HistoryMessage {
                content: without_user_prompt_submit_hook_parts(&entry.content),
                ..entry.clone()
            }
        } else {
            entry.clone()
        };

        if message.role == "system" {
            return;
        }
        let origin_kind = origin_kind_str(&message.origin);
        let origin_class = if message.role == "user" {
            Some(classify_user_origin(origin_opt(&message.origin)))
        } else {
            None
        };
        let is_task_origin = origin_class == Some(UserOriginClass::Task);
        let prev_role_at_entry = self.prev_non_task_role.clone();
        if !is_task_origin {
            self.prev_non_task_role = Some(message.role.clone());
        }

        if message.role == "user" {
            for part in &hook_parts {
                self.push_marker("hook", Some(user_prompt_submit_hook_marker_payload(part)));
            }
            if matches!(
                origin_class,
                Some(UserOriginClass::Hidden) | Some(UserOriginClass::OpeningTrigger)
            ) {
                if origin_class == Some(UserOriginClass::OpeningTrigger) {
                    let is_subagent = message
                        .origin
                        .as_object()
                        .and_then(|o| o.get("name"))
                        .and_then(Value::as_str)
                        == Some("subagent");
                    let opening = if is_subagent {
                        Some(self.fold_turn_opening_input(&message))
                    } else {
                        None
                    };
                    let prompt = opening.as_ref().and_then(|o| {
                        if o.text.is_empty() {
                            None
                        } else {
                            Some(o.text.clone())
                        }
                    });
                    let attachment_ids = opening.and_then(|o| o.attachment_ids);
                    self.start_turn(map_origin(&message), prompt, attachment_ids, None);
                }
                return;
            }
            let marker_key = origin_kind.and_then(marker_user_origin);
            if origin_class == Some(UserOriginClass::Marker) {
                if let Some(key) = marker_key {
                    let payload = json!({
                        "text": text_of_parts(&message.content),
                        "origin": message.origin.clone(),
                    });
                    self.push_marker(key, Some(payload));
                    return;
                }
            }
            let steer_kind = origin_kind.unwrap_or("user");
            let opens_as_turn_prompt = !message.id.is_empty()
                && self
                    .turn_prompt_ids
                    .as_ref()
                    .is_some_and(|set| set.contains(&message.id));
            let steered_prompt_ids = if !opens_as_turn_prompt && !message.id.is_empty() {
                self.steered_by_message_id.get(&message.id).cloned()
            } else {
                None
            };
            let steered_by_id = steered_prompt_ids.is_some();
            if steered_by_id && !message.id.is_empty() {
                self.steered_by_message_id.remove(&message.id);
                self.consumed_steer_message_ids.insert(message.id.clone());
            }
            let content_key =
                if opens_as_turn_prompt || steered_by_id || self.steered_contents.is_empty() {
                    None
                } else {
                    serde_json::to_string(&message.content).ok()
                };
            let steered_remaining = content_key
                .as_ref()
                .and_then(|key| self.steered_contents.get(key))
                .and_then(|by_kind| by_kind.get(steer_kind))
                .copied()
                .unwrap_or(0);
            if steered_by_id || steered_remaining > 0 {
                if !steered_by_id {
                    if let Some(key) = content_key.as_ref() {
                        if let Some(by_kind) = self.steered_contents.get_mut(key) {
                            by_kind.insert(steer_kind.to_string(), steered_remaining - 1);
                        }
                        let consumed = self
                            .consumed_steered_contents
                            .entry(key.clone())
                            .or_default();
                        let prev = consumed.get(steer_kind).copied().unwrap_or(0);
                        consumed.insert(steer_kind.to_string(), prev + 1);
                    }
                }
                let caller = self.extract_bundled_skill_markers(&message);
                let opening = self.fold_turn_opening_input(&caller);
                let prompt_ids = steered_prompt_ids.filter(|ids| !ids.is_empty());
                self.pending_notification_frames.push(PendingNotificationFrame {
                    text: opening.text,
                    task_id: None,
                    attachment_ids: opening.attachment_ids,
                    prompt_ids,
                    origin: project_transcript_user_origin(origin_opt(&message.origin)),
                    steered: true,
                });
                return;
            }
            if origin_class == Some(UserOriginClass::Slash) {
                if let Some(key) = marker_key {
                    let opening = self.fold_turn_opening_input(&message);
                    self.push_marker(
                        key,
                        Some(json!({
                            "text": opening.text,
                            "origin": message.origin.clone(),
                        })),
                    );
                    let trigger_prompt_id = trigger_prompt_id_of(&message);
                    self.start_turn(
                        map_origin(&message),
                        Some(opening.text),
                        opening.attachment_ids,
                        trigger_prompt_id,
                    );
                    return;
                }
            }
            if is_task_origin {
                let task_id = message
                    .origin
                    .as_object()
                    .and_then(|o| o.get("taskId"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let opens_own = match &self.task_origin_turn_task_ids {
                    None => !matches!(
                        prev_role_at_entry.as_deref(),
                        Some("assistant") | Some("tool")
                    ),
                    Some(set) => match task_id.as_deref() {
                        None => true,
                        Some(id) => set.contains(id) || origin_kind == Some("background_task"),
                    },
                };
                if opens_own {
                    let opening = self.fold_turn_opening_input(&message);
                    self.start_turn(
                        map_origin(&message),
                        Some(opening.text),
                        opening.attachment_ids,
                        None,
                    );
                    return;
                }
                self.pending_notification_frames.push(PendingNotificationFrame {
                    text: notification_frame_text(&text_of_parts(&message.content)),
                    task_id,
                    attachment_ids: None,
                    prompt_ids: None,
                    origin: None,
                    steered: false,
                });
                return;
            }
            let bundled = bundled_skill_activations(&message);
            if !bundled.is_empty() {
                let caller = self.extract_bundled_skill_markers(&message);
                let opening = self.fold_turn_opening_input(&caller);
                let trigger_prompt_id = trigger_prompt_id_of(&message);
                self.start_turn(
                    map_origin(&message),
                    Some(opening.text),
                    opening.attachment_ids,
                    trigger_prompt_id,
                );
                return;
            }
            let opening = self.fold_turn_opening_input(&message);
            let trigger_prompt_id = trigger_prompt_id_of(&message);
            self.start_turn(
                map_origin(&message),
                Some(opening.text),
                opening.attachment_ids,
                trigger_prompt_id,
            );
            return;
        }

        if message.role == "assistant" {
            self.ensure_turn(TurnOrigin::Other { payload: None });
            let pending = std::mem::take(&mut self.pending_notification_frames);
            if let Some(current) = self.turn.as_mut() {
                let step_ordinal = current.steps.len() as f64 + 1.0;
                let step_id = format!("{}.{}", current.turn_id, step_ordinal as i64);
                let mut frames = Vec::new();
                let mut frame_count = 0usize;
                let mut next_frame_id = || {
                    frame_count += 1;
                    format!("{step_id}.f{frame_count}")
                };
                for p in pending {
                    frames.push(TranscriptFrame::Text(TextFrame {
                        kind: "text",
                        role: TextFrameRole::User,
                        frame_id: next_frame_id(),
                        text: p.text,
                        attachment_ids: p.attachment_ids,
                        task_id: p.task_id,
                        prompt_ids: p.prompt_ids,
                        origin: p.origin,
                    }));
                }
                for part in &message.content {
                    match part_type(part) {
                        Some("text") => {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                if !text.is_empty() {
                                    frames.push(TranscriptFrame::Text(TextFrame {
                                        kind: "text",
                                        role: TextFrameRole::Assistant,
                                        frame_id: next_frame_id(),
                                        text: text.to_string(),
                                        attachment_ids: None,
                                        task_id: None,
                                        prompt_ids: None,
                                        origin: None,
                                    }));
                                }
                            }
                        }
                        Some("think") => {
                            let hidden = part.get("hidden").and_then(Value::as_bool) == Some(true);
                            if !hidden {
                                if let Some(think) = part.get("think").and_then(Value::as_str) {
                                    if !think.is_empty() {
                                        frames.push(TranscriptFrame::Thinking(ThinkingFrame {
                                            kind: "thinking",
                                            frame_id: next_frame_id(),
                                            text: think.to_string(),
                                        }));
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                for call in &message.toolCalls {
                    frames.push(TranscriptFrame::Tool(ToolCallFrame {
                        kind: "tool",
                        frame_id: format!("{step_id}.{}", call.id),
                        tool_call_id: call.id.clone(),
                        name: call.name.clone(),
                        view: None,
                        state: ToolFrameState::Running,
                        input: parse_arguments(&call.arguments),
                        output: None,
                        display: None,
                        error: None,
                        input_text: None,
                        progress: None,
                        task_id: None,
                        approval_id: None,
                        agent_refs: None,
                    }));
                }
                current.steps.push(InternalStepDraft {
                    step_id,
                    ordinal: step_ordinal,
                    frames,
                    usage: parse_step_usage(&message.usage),
                    llm_timing: parse_step_timing(&message.llmTiming),
                });
            }
            self.sync_turn_item();
            return;
        }

        if message.role == "tool" {
            let tool_call_id = if message.toolCallId.is_empty() {
                return;
            } else {
                &message.toolCallId
            };
            let output = tool_output_of(&message);
            let error = if message.isError {
                Some(text_of_parts(&message.content))
            } else {
                None
            };
            let mut updated = false;
            if let Some(turn) = self.turn.as_mut() {
                'outer: for step in turn.steps.iter_mut().rev() {
                    for frame in step.frames.iter_mut().rev() {
                        if let TranscriptFrame::Tool(tool) = frame {
                            if tool.tool_call_id == *tool_call_id {
                                tool.state = if message.isError {
                                    ToolFrameState::Error
                                } else {
                                    ToolFrameState::Done
                                };
                                tool.output = Some(output);
                                tool.error = error;
                                updated = true;
                                break 'outer;
                            }
                        }
                    }
                }
            }
            if updated {
                self.sync_turn_item();
            }
        }
    }

    fn snapshot(&self) -> AgentTranscriptSnapshot {
        AgentTranscriptSnapshot {
            items: self.items.clone(),
            tasks: Vec::new(),
            interactions: Vec::new(),
            attachments: self.attachments.clone(),
            prompts: Vec::new(),
            has_more_older: None,
        }
    }

    pub fn result(&self) -> AgentTranscriptSnapshot {
        if !self.pending_notification_frames.iter().any(|p| p.steered) {
            return self.snapshot();
        }
        let mut temp = Self {
            items: self.items.clone(),
            turn_indices: self.turn_indices.clone(),
            attachments: self.attachments.clone(),
            steered_contents: HashMap::new(),
            consumed_steered_contents: HashMap::new(),
            steered_by_message_id: HashMap::new(),
            consumed_steer_message_ids: HashSet::new(),
            task_origin_turn_task_ids: None,
            turn_prompt_ids: None,
            turn: self.turn.clone(),
            pending_notification_frames: self.pending_notification_frames.clone(),
            next_ordinal: self.next_ordinal,
            marker_count: self.marker_count,
            prev_non_task_role: self.prev_non_task_role.clone(),
        };
        temp.flush_steered_leftovers();
        temp.snapshot()
    }
}

impl WireMessageProjector for HistoryMessageProjector {
    fn sync_options(&mut self, options: Option<&HistoryScanOptions>) {
        let converted = options.map(HistoryProjectionOptions::from_scan_options);
        HistoryMessageProjector::sync_options(self, converted.as_ref());
    }

    fn add(&mut self, message: &HistoryMessage) {
        HistoryMessageProjector::add(self, message);
    }

    fn result(&self) -> AgentTranscriptSnapshot {
        HistoryMessageProjector::result(self)
    }
}

pub fn create_history_message_projector() -> HistoryMessageProjector {
    HistoryMessageProjector::new()
}

pub fn group_messages_into_snapshot(
    messages: &[HistoryMessage],
    options: Option<&HistoryProjectionOptions>,
) -> AgentTranscriptSnapshot {
    let mut projector = create_history_message_projector();
    projector.sync_options(options);
    for message in messages {
        projector.add(message);
    }
    projector.result()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_part(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn user_msg(id: &str, text: &str) -> HistoryMessage {
        HistoryMessage {
            id: id.to_string(),
            role: "user".to_string(),
            content: vec![text_part(text)],
            ..Default::default()
        }
    }

    fn assistant_msg(
        content: Vec<Value>,
        tool_calls: Vec<HistoryToolCall>,
    ) -> HistoryMessage {
        HistoryMessage {
            role: "assistant".to_string(),
            content,
            toolCalls: tool_calls,
            ..Default::default()
        }
    }

    fn tool_msg(call_id: &str, content: Vec<Value>, is_error: bool) -> HistoryMessage {
        HistoryMessage {
            role: "tool".to_string(),
            toolCallId: call_id.to_string(),
            content,
            isError: is_error,
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn groups_basic_user_assistant_and_tool_lifecycle() {
        let msgs = vec![
            user_msg("p1", "check file"),
            assistant_msg(
                vec![
                    json!({ "type": "think", "think": "reasoning" }),
                    json!({ "type": "think", "think": "secret", "hidden": true }),
                    text_part("Let me check."),
                ],
                vec![HistoryToolCall {
                    id: "c1".into(),
                    name: "read".into(),
                    arguments: Value::String(r#"{"path":"a.rs"}"#.into()),
                }],
            ),
            tool_msg("c1", vec![text_part("fn main() {}")], false),
        ];
        let snap = group_messages_into_snapshot(&msgs, None);
        assert_eq!(snap.items.len(), 1);
        let TranscriptItem::Turn(turn) = &snap.items[0] else {
            panic!("expected turn");
        };
        assert_eq!(turn.turn_id, "t0");
        assert_eq!(turn.trigger_prompt_id.as_deref(), Some("p1"));
        assert_eq!(turn.prompt.as_deref(), Some("check file"));
        assert_eq!(turn.steps.len(), 1);
        let step = &turn.steps[0];
        assert_eq!(step.step_id, "t0.1");
        assert_eq!(step.frames.len(), 3);
        assert!(matches!(&step.frames[0], TranscriptFrame::Thinking(t) if t.text == "reasoning"));
        assert!(matches!(&step.frames[1], TranscriptFrame::Text(t) if t.text == "Let me check."));
        let TranscriptFrame::Tool(tool) = &step.frames[2] else {
            panic!("expected tool frame");
        };
        assert_eq!(tool.state, ToolFrameState::Done);
        assert_eq!(tool.input, Some(json!({ "path": "a.rs" })));
        assert_eq!(tool.output, Some(json!("fn main() {}")));
    }

    #[core::prelude::v1::test]
    fn emits_hook_and_bundled_skill_markers() {
        let msgs = vec![HistoryMessage {
            id: "u1".into(),
            role: "user".into(),
            content: vec![
                json!({
                    "type": "text",
                    "text": "<hook_result hook_event=\"UserPromptSubmit\">\nhook body\n</hook_result>",
                    "meta": { "source": USER_PROMPT_SUBMIT_HOOK_SOURCE }
                }),
                text_part("SKILL BODY"),
                text_part("real prompt"),
            ],
            origin: json!({
                "kind": "user",
                "skillActivations": [{
                    "activationId": "act1",
                    "skillName": "demo",
                    "skillArgs": "--fast"
                }]
            }),
            ..Default::default()
        }];
        let snap = group_messages_into_snapshot(&msgs, None);
        assert_eq!(snap.items.len(), 3);
        let TranscriptItem::Marker(hook) = &snap.items[0] else {
            panic!("expected hook marker");
        };
        assert_eq!(hook.marker, "hook");
        assert_eq!(
            hook.payload,
            Some(json!({ "hookEvent": "UserPromptSubmit", "content": "hook body" }))
        );
        let TranscriptItem::Marker(skill) = &snap.items[1] else {
            panic!("expected skill marker");
        };
        assert_eq!(skill.marker, "skill");
        assert_eq!(skill.payload.as_ref().unwrap()["text"], "SKILL BODY");
        let TranscriptItem::Turn(turn) = &snap.items[2] else {
            panic!("expected turn");
        };
        assert_eq!(turn.prompt.as_deref(), Some("real prompt"));
    }

    #[core::prelude::v1::test]
    fn handles_steered_messages_and_non_mutating_result() {
        let mut projector = create_history_message_projector();
        let options = HistoryProjectionOptions {
            steeredByMessageId: json!({ "s1": ["prompt-s1"] }),
            ..Default::default()
        };
        projector.sync_options(Some(&options));
        projector.add(&user_msg("p1", "first"));
        projector.add(&user_msg("s1", "steered note"));

        let snap = projector.result();
        assert_eq!(snap.items.len(), 1);
        let TranscriptItem::Turn(turn) = &snap.items[0] else {
            panic!("expected turn");
        };
        assert_eq!(turn.steps.len(), 1);
        assert_eq!(turn.steps[0].frames.len(), 1);
        let TranscriptFrame::Text(frame) = &turn.steps[0].frames[0] else {
            panic!("expected steered user text frame");
        };
        assert_eq!(frame.role, TextFrameRole::User);
        assert_eq!(frame.text, "steered note");
        assert_eq!(frame.prompt_ids, Some(vec!["prompt-s1".to_string()]));

        // Subsequent assistant step must still receive the pending steered frame.
        projector.add(&assistant_msg(vec![text_part("reply")], Vec::new()));
        let after = projector.result();
        let TranscriptItem::Turn(turn_after) = &after.items[0] else {
            panic!("expected turn");
        };
        assert_eq!(turn_after.steps.len(), 1);
        assert_eq!(turn_after.steps[0].frames.len(), 2);
        assert!(matches!(&turn_after.steps[0].frames[0], TranscriptFrame::Text(f) if f.role == TextFrameRole::User));
        assert!(matches!(&turn_after.steps[0].frames[1], TranscriptFrame::Text(f) if f.role == TextFrameRole::Assistant));
    }

    #[core::prelude::v1::test]
    fn parses_task_notification_and_daemon_media_outputs() {
        let notif = "<notification>\nTitle: Build done\nSeverity: info\nAll tests green\n<output-preview>ignored</output-preview>\n</notification>";
        assert_eq!(notification_frame_text(notif), "Build done\nAll tests green");

        let msgs = vec![
            user_msg("p1", "run"),
            assistant_msg(
                vec![],
                vec![HistoryToolCall {
                    id: "t1".into(),
                    name: "shot".into(),
                    arguments: Value::Null,
                }],
            ),
            HistoryMessage {
                role: "user".into(),
                content: vec![text_part(notif)],
                origin: json!({ "kind": "task_notification", "taskId": "bg-1" }),
                ..Default::default()
            },
            assistant_msg(vec![text_part("done")], Vec::new()),
            tool_msg(
                "t1",
                vec![
                    text_part("ok"),
                    json!({
                        "type": "image_url",
                        "source": { "kind": "url", "url": "kimi-file://file-99?x=1" },
                        "name": "cap.png"
                    }),
                ],
                false,
            ),
        ];
        let snap = group_messages_into_snapshot(&msgs, None);
        let TranscriptItem::Turn(turn) = &snap.items[0] else {
            panic!("expected turn");
        };
        assert_eq!(turn.steps.len(), 2);
        assert!(matches!(
            &turn.steps[1].frames[0],
            TranscriptFrame::Text(f) if f.task_id.as_deref() == Some("bg-1") && f.text == "Build done\nAll tests green"
        ));
        let TranscriptFrame::Tool(tool) = &turn.steps[0].frames[0] else {
            panic!("expected tool frame");
        };
        let arr = tool.output.as_ref().unwrap().as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[1]["source"]["file_id"], "file-99");
        assert_eq!(arr[1]["name"], "cap.png");
    }

    #[core::prelude::v1::test]
    fn preserves_slash_marker_and_subagent_opening_trigger() {
        let msgs = vec![
            HistoryMessage {
                id: "cmd1".into(),
                role: "user".into(),
                content: vec![text_part("/review")],
                origin: json!({
                    "kind": "skill_activation",
                    "trigger": "user-slash",
                    "skillName": "review"
                }),
                ..Default::default()
            },
            HistoryMessage {
                role: "user".into(),
                content: vec![text_part("subagent brief")],
                origin: json!({ "kind": "system_trigger", "name": "subagent" }),
                ..Default::default()
            },
            HistoryMessage {
                role: "user".into(),
                content: vec![text_part("hidden")],
                origin: json!({ "kind": "injection" }),
                ..Default::default()
            },
        ];
        let snap = group_messages_into_snapshot(&msgs, None);
        assert_eq!(snap.items.len(), 3);
        assert!(matches!(&snap.items[0], TranscriptItem::Marker(m) if m.marker == "skill"));
        assert!(matches!(&snap.items[1], TranscriptItem::Turn(t) if t.trigger_prompt_id.as_deref() == Some("cmd1")));
        assert!(matches!(&snap.items[2], TranscriptItem::Turn(t) if t.prompt.as_deref() == Some("subagent brief")));
    }

    #[core::prelude::v1::test]
    fn implements_wire_message_projector_trait() {
        let mut projector = create_history_message_projector();
        let scan = HistoryScanOptions {
            taskOriginTurnTaskIds: ["bg-own".to_string()].into_iter().collect(),
            turnPromptIds: ["p-turn".to_string()].into_iter().collect(),
            steeredByMessageId: vec![("p-turn".to_string(), vec!["ignored".to_string()])],
            steeredContents: Vec::new(),
        };
        WireMessageProjector::sync_options(&mut projector, Some(&scan));
        WireMessageProjector::add(&mut projector, &user_msg("p-turn", "explicit turn"));
        let snap = WireMessageProjector::result(&projector);
        assert_eq!(snap.items.len(), 1);
        assert!(matches!(&snap.items[0], TranscriptItem::Turn(t) if t.prompt.as_deref() == Some("explicit turn")));
    }
}
