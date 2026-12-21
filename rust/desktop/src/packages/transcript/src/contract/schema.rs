//! Port of `packages/transcript/src/contract/schema.ts` (452 lines).
//!
//! The TS module is a set of zod schemas: each schema both declares the wire
//! shape of a transcript record and validates/decodes it. The Rust model layer
//! (`model/*`, `ops/operation`, `granularity/grade`, `store/transcriptStore`)
//! already declares the decoded shapes, so this port carries the validation
//! half: one `parse_*` function per zod schema that accepts the same JSON
//! values and returns the same typed value (or a `SchemaIssue` list), with the
//! same required/optional fields and the same defaults.
//!
//! Semantics mirrored from zod: absent optional keys are `None`, but an
//! explicit `null` only passes where the TS schema says `z.unknown()`
//! (or `nullable`); unknown object keys are ignored (zod strips them);
//! `z.string().min(1)` rejects empty strings; `z.number().int()` rejects
//! fractional numbers.
//!
//! Representation limits of the Rust model: `TranscriptAttachment.size` is
//! `Option<i64>` and transcript sequence numbers are `i64`, so a fractional or
//! out-of-range number is reported as an issue instead of being silently
//! truncated.

#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::BTreeMap;

use crate::packages::transcript::src::granularity::grade::{TranscriptGrade, TranscriptGradeSpec};
use crate::packages::transcript::src::model::attachment::{AttachmentSource, TranscriptAttachment};
use crate::packages::transcript::src::model::frame::{
    AgentRef, AgentRefRole, NoticeFrame, NoticeFrameLevel, TextFrame, TextFrameRole, ThinkingFrame,
    ToolCallFrame, ToolFrameProgress, ToolFrameProgressKind, ToolFrameState, TranscriptFrame,
    TranscriptSkillActivation, TranscriptUserOrigin,
};
use crate::packages::transcript::src::model::ids::{
    AgentId, AttachmentId, FrameId, InteractionId, MarkerId, PromptId, StepId, TaskId, TaskRefId, TurnId,
};
use crate::packages::transcript::src::model::interaction::{
    InteractionKind, InteractionState, TranscriptInteraction,
};
use crate::packages::transcript::src::model::item::{
    TranscriptItem, TranscriptMarker, TranscriptTaskRef,
};
use crate::packages::transcript::src::model::prompt::{TranscriptPrompt, TranscriptPromptStatus};
use crate::packages::transcript::src::model::task::{TaskKind, TaskState, TranscriptTask};
use crate::packages::transcript::src::model::turn::{
    StepRetry, StepState, StepTiming, StepUsage, TranscriptStep, TranscriptTurn, TranscriptUsage,
    TurnOrigin, TurnState,
};
use crate::packages::transcript::src::ops::operation::{
    AgentTranscriptSnapshot, AppendTarget, StepHeader, TranscriptOpBatch, TranscriptOperation,
    TurnHeader,
};
use crate::packages::transcript::src::store::transcriptStore::AgentDescriptor;

pub const TS_SOURCE: &str = "packages/transcript/src/contract/schema.ts";
pub const TS_LINES: usize = 452;

pub const TS_FUNCTIONS: &[&str] = &["isPlainAgentId"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("turnIdSchema", "const"),
    ("stepIdSchema", "const"),
    ("frameIdSchema", "const"),
    ("taskIdSchema", "const"),
    ("agentIdSchema", "const"),
    ("isPlainAgentId", "function"),
    ("turnOriginSchema", "const"),
    ("transcriptUsageSchema", "const"),
    ("stepUsageSchema", "const"),
    ("stepTimingSchema", "const"),
    ("stepRetrySchema", "const"),
    ("turnStateSchema", "const"),
    ("stepStateSchema", "const"),
    ("transcriptSkillActivationSchema", "const"),
    ("transcriptUserOriginSchema", "const"),
    ("textFrameSchema", "const"),
    ("thinkingFrameSchema", "const"),
    ("agentRefSchema", "const"),
    ("toolFrameProgressSchema", "const"),
    ("toolCallFrameSchema", "const"),
    ("interactionSchema", "const"),
    ("noticeFrameSchema", "const"),
    ("transcriptFrameSchema", "const"),
    ("transcriptStepSchema", "const"),
    ("transcriptTurnSchema", "const"),
    ("transcriptMarkerSchema", "const"),
    ("transcriptTaskRefSchema", "const"),
    ("transcriptItemSchema", "const"),
    ("transcriptTaskSchema", "const"),
    ("attachmentSchema", "const"),
    ("transcriptPromptSchema", "const"),
    ("agentTranscriptSnapshotSchema", "const"),
    ("turnHeaderSchema", "const"),
    ("stepHeaderSchema", "const"),
    ("appendTargetSchema", "const"),
    ("transcriptOperationSchema", "const"),
    ("transcriptOpBatchSchema", "const"),
    ("transcriptGradeSchema", "const"),
    ("transcriptSeqSchema", "const"),
    ("transcriptGradeSpecSchema", "const"),
    ("transcriptSubscribeV2PayloadSchema", "const"),
    ("TranscriptSubscribeV2Payload", "type"),
    ("transcriptQuerySchema", "const"),
    ("agentDescriptorSchema", "const"),
    ("transcriptResponseSchema", "const"),
    ("transcriptOpsCatchupResponseSchema", "const"),
    ("transcriptUserMessageSchema", "const"),
    ("transcriptUserMessagesResponseSchema", "const"),
    ("transcriptPlanReviewSchema", "const"),
    ("transcriptPlanEntrySchema", "const"),
    ("transcriptPlanResponseSchema", "const"),
    ("transcriptResetPayloadSchema", "const"),
    ("transcriptOpsPayloadSchema", "const"),
];

// ---------------------------------------------------------------------------
// Issue reporting (the Rust analogue of zod's error list / addIssue)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaIssue {
    pub code: String,
    pub message: String,
    pub path: Vec<String>,
}

impl SchemaIssue {
    pub fn new(code: &str, message: &str, path: Vec<String>) -> Self {
        Self { code: code.to_string(), message: message.to_string(), path }
    }
}

const INVALID_TYPE: &str = "invalid_type";

fn issue(path: &[&str], message: &str) -> SchemaIssue {
    SchemaIssue::new(INVALID_TYPE, message, path.iter().map(|p| (*p).to_string()).collect())
}

// ---------------------------------------------------------------------------
// Small field helpers
// ---------------------------------------------------------------------------

fn required_str<'a>(obj: &'a serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<&'a str, SchemaIssue> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| issue(path, &format!("{key}: expected string")))
}

fn required_non_empty_str(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    path: &[&str],
) -> Result<String, SchemaIssue> {
    let text = required_str(obj, key, path)?;
    if text.is_empty() {
        return Err(issue(path, &format!("{key}: expected a non-empty string")));
    }
    Ok(text.to_string())
}

fn required_bool(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<bool, SchemaIssue> {
    obj.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| issue(path, &format!("{key}: expected boolean")))
}

fn required_number(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<f64, SchemaIssue> {
    obj.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| issue(path, &format!("{key}: expected number")))
}

fn required_int(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<f64, SchemaIssue> {
    let number = required_number(obj, key, path)?;
    if number.fract() != 0.0 {
        return Err(issue(path, &format!("{key}: expected integer")));
    }
    Ok(number)
}

/// `z.string().optional()`: absent is `None`; `null` is rejected.
fn optional_str(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<Option<String>, SchemaIssue> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(issue(path, &format!("{key}: expected string"))),
    }
}

/// `z.unknown().optional()`: anything present (including `null`) is kept.
fn optional_unknown(obj: &serde_json::Map<String, Value>, key: &str) -> Option<Value> {
    obj.get(key).cloned()
}

/// `z.number().optional()`: absent is `None`; `null` is rejected.
fn optional_number(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<Option<f64>, SchemaIssue> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| issue(path, &format!("{key}: expected number"))),
    }
}

fn optional_int(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<Option<f64>, SchemaIssue> {
    match optional_number(obj, key, path)? {
        None => Ok(None),
        Some(number) if number.fract() == 0.0 => Ok(Some(number)),
        Some(_) => Err(issue(path, &format!("{key}: expected integer"))),
    }
}

fn optional_bool(obj: &serde_json::Map<String, Value>, key: &str, path: &[&str]) -> Result<Option<bool>, SchemaIssue> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(issue(path, &format!("{key}: expected boolean"))),
    }
}

fn string_array(value: &Value, path: &[&str]) -> Result<Vec<String>, SchemaIssue> {
    let entries = value.as_array().ok_or_else(|| issue(path, "expected array"))?;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry.as_str() {
            Some(text) => out.push(text.to_string()),
            None => return Err(issue(path, "expected string[]")),
        }
    }
    Ok(out)
}

fn record_array(value: &Value, path: &[&str]) -> Result<Vec<Value>, SchemaIssue> {
    let entries = value.as_array().ok_or_else(|| issue(path, "expected array"))?;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        if !entry.is_object() {
            return Err(issue(path, "expected Record<string, unknown>[]"));
        }
        out.push(entry.clone());
    }
    Ok(out)
}

fn optional_string_array(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    path: &[&str],
) -> Result<Option<Vec<String>>, SchemaIssue> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => string_array(value, path).map(Some),
    }
}

fn optional_record_array(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    path: &[&str],
) -> Result<Option<Vec<Value>>, SchemaIssue> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => record_array(value, path).map(Some),
    }
}

fn object<'a>(value: &'a Value, path: &[&str]) -> Result<&'a serde_json::Map<String, Value>, SchemaIssue> {
    value.as_object().ok_or_else(|| issue(path, "expected object"))
}

fn array<'a>(value: &'a Value, path: &[&str]) -> Result<&'a Vec<Value>, SchemaIssue> {
    value.as_array().ok_or_else(|| issue(path, "expected array"))
}

fn is_non_negative_int(value: &Value) -> Option<i64> {
    let number = value.as_f64()?;
    if number.fract() != 0.0 || !(0.0..I64_UPPER_EXCLUSIVE).contains(&number) {
        return None;
    }
    Some(number as i64)
}

/// `2^63` is the first f64 above `i64::MAX`; anything below it casts exactly.
const I64_UPPER_EXCLUSIVE: f64 = 9_223_372_036_854_775_808.0;
/// `-2^63` is exactly `i64::MIN`.
const I64_LOWER_INCLUSIVE: f64 = -9_223_372_036_854_775_808.0;

// ---------------------------------------------------------------------------
// Id schemas (`z.string().min(1)`)
// ---------------------------------------------------------------------------

pub const AGENT_ID_PATTERN_MAX: usize = 128;

pub fn validate_non_empty_id(value: &Value) -> Result<String, SchemaIssue> {
    match value.as_str() {
        Some(text) if !text.is_empty() => Ok(text.to_string()),
        _ => Err(issue(&[], "expected a non-empty string")),
    }
}

pub fn parse_turn_id(value: &Value) -> Option<TurnId> {
    validate_non_empty_id(value).ok()
}

pub fn parse_step_id(value: &Value) -> Option<StepId> {
    validate_non_empty_id(value).ok()
}

pub fn parse_frame_id(value: &Value) -> Option<FrameId> {
    validate_non_empty_id(value).ok()
}

pub fn parse_task_id(value: &Value) -> Option<TaskId> {
    validate_non_empty_id(value).ok()
}

pub fn parse_agent_id(value: &Value) -> Option<AgentId> {
    validate_non_empty_id(value).ok()
}

// ---------------------------------------------------------------------------
// `isPlainAgentId`
// ---------------------------------------------------------------------------

/// `/^[A-Za-z0-9._-]{1,128}$/` matches ASCII only (the JS regex counts UTF-16
/// code units, but every non-ASCII character fails the class either way).
pub fn is_agent_id_pattern(agent_id: &str) -> bool {
    (1..=AGENT_ID_PATTERN_MAX).contains(&agent_id.len())
        && agent_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

pub fn is_plain_agent_id(agent_id: &str) -> bool {
    is_agent_id_pattern(agent_id) && agent_id != "." && agent_id != ".."
}

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

pub const TURN_STATES: &[&str] = &["queued", "running", "completed", "failed", "cancelled"];
pub const STEP_STATES: &[&str] = &["running", "completed", "interrupted", "failed"];
pub const AGENT_REF_ROLES: &[&str] = &["child", "member"];
pub const TOOL_FRAME_PROGRESS_KINDS: &[&str] = &["stdout", "stderr", "progress", "status", "custom"];
pub const TOOL_FRAME_STATES: &[&str] = &["running", "done", "error"];
pub const INTERACTION_KINDS: &[&str] = &["approval", "question"];
pub const INTERACTION_STATES: &[&str] = &[
    "pending", "approved", "rejected", "cancelled", "answered", "dismissed",
];
pub const NOTICE_FRAME_LEVELS: &[&str] = &["error", "warning", "info"];
pub const TASK_KINDS: &[&str] = &["shell", "subagent", "tool", "other"];
pub const TASK_STATES: &[&str] = &["running", "completed", "failed", "timed_out", "killed", "lost"];
pub const PROMPT_STATUSES: &[&str] = &["running", "queued", "blocked", "completed", "failed", "aborted"];
pub const AGENT_DESCRIPTOR_TYPES: &[&str] = &["main", "sub", "independent"];
pub const PLAN_REVIEW_STATES: &[&str] = &["pending", "approved", "rejected", "cancelled"];
pub const PLAN_ENTRY_SOURCES: &[&str] = &["interaction", "display", "output"];
pub const TRANSCRIPT_GRADES: &[&str] = &["off", "turn", "block", "delta"];
pub const ATTACHMENT_SOURCE_KINDS: &[&str] = &["url", "file", "session_media"];
pub const TEXT_FRAME_ROLES: &[&str] = &["assistant", "user"];

pub fn parse_turn_state(value: &Value) -> Option<TurnState> {
    match value.as_str()? {
        "queued" => Some(TurnState::Queued),
        "running" => Some(TurnState::Running),
        "completed" => Some(TurnState::Completed),
        "failed" => Some(TurnState::Failed),
        "cancelled" => Some(TurnState::Cancelled),
        _ => None,
    }
}

pub fn parse_step_state(value: &Value) -> Option<StepState> {
    match value.as_str()? {
        "running" => Some(StepState::Running),
        "completed" => Some(StepState::Completed),
        "interrupted" => Some(StepState::Interrupted),
        "failed" => Some(StepState::Failed),
        _ => None,
    }
}

pub fn parse_task_kind(value: &Value) -> Option<TaskKind> {
    match value.as_str()? {
        "shell" => Some(TaskKind::Shell),
        "subagent" => Some(TaskKind::Subagent),
        "tool" => Some(TaskKind::Tool),
        "other" => Some(TaskKind::Other),
        _ => None,
    }
}

pub fn parse_task_state(value: &Value) -> Option<TaskState> {
    match value.as_str()? {
        "running" => Some(TaskState::Running),
        "completed" => Some(TaskState::Completed),
        "failed" => Some(TaskState::Failed),
        "timed_out" => Some(TaskState::TimedOut),
        "killed" => Some(TaskState::Killed),
        "lost" => Some(TaskState::Lost),
        _ => None,
    }
}

pub fn parse_prompt_status(value: &Value) -> Option<TranscriptPromptStatus> {
    match value.as_str()? {
        "running" => Some(TranscriptPromptStatus::Running),
        "queued" => Some(TranscriptPromptStatus::Queued),
        "blocked" => Some(TranscriptPromptStatus::Blocked),
        "completed" => Some(TranscriptPromptStatus::Completed),
        "failed" => Some(TranscriptPromptStatus::Failed),
        "aborted" => Some(TranscriptPromptStatus::Aborted),
        _ => None,
    }
}

pub fn parse_interaction_kind(value: &Value) -> Option<InteractionKind> {
    match value.as_str()? {
        "approval" => Some(InteractionKind::Approval),
        "question" => Some(InteractionKind::Question),
        _ => None,
    }
}

pub fn parse_interaction_state(value: &Value) -> Option<InteractionState> {
    match value.as_str()? {
        "pending" => Some(InteractionState::Pending),
        "approved" => Some(InteractionState::Approved),
        "rejected" => Some(InteractionState::Rejected),
        "cancelled" => Some(InteractionState::Cancelled),
        "answered" => Some(InteractionState::Answered),
        "dismissed" => Some(InteractionState::Dismissed),
        _ => None,
    }
}

pub fn parse_tool_frame_state(value: &Value) -> Option<ToolFrameState> {
    match value.as_str()? {
        "running" => Some(ToolFrameState::Running),
        "done" => Some(ToolFrameState::Done),
        "error" => Some(ToolFrameState::Error),
        _ => None,
    }
}

pub fn parse_tool_frame_progress_kind(value: &Value) -> Option<ToolFrameProgressKind> {
    match value.as_str()? {
        "stdout" => Some(ToolFrameProgressKind::Stdout),
        "stderr" => Some(ToolFrameProgressKind::Stderr),
        "progress" => Some(ToolFrameProgressKind::Progress),
        "status" => Some(ToolFrameProgressKind::Status),
        "custom" => Some(ToolFrameProgressKind::Custom),
        _ => None,
    }
}

pub fn parse_notice_frame_level(value: &Value) -> Option<NoticeFrameLevel> {
    match value.as_str()? {
        "error" => Some(NoticeFrameLevel::Error),
        "warning" => Some(NoticeFrameLevel::Warning),
        "info" => Some(NoticeFrameLevel::Info),
        _ => None,
    }
}

pub fn parse_agent_ref_role(value: &Value) -> Option<AgentRefRole> {
    match value.as_str()? {
        "child" => Some(AgentRefRole::Child),
        "member" => Some(AgentRefRole::Member),
        _ => None,
    }
}

pub fn parse_text_frame_role(value: &Value) -> Option<TextFrameRole> {
    match value.as_str()? {
        "assistant" => Some(TextFrameRole::Assistant),
        "user" => Some(TextFrameRole::User),
        _ => None,
    }
}

pub fn parse_agent_descriptor_type(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    AGENT_DESCRIPTOR_TYPES.contains(&text).then(|| text.to_string())
}

pub fn parse_plan_entry_source(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    PLAN_ENTRY_SOURCES.contains(&text).then(|| text.to_string())
}

pub fn parse_plan_review_state(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    PLAN_REVIEW_STATES.contains(&text).then(|| text.to_string())
}

// ---------------------------------------------------------------------------
// turnOriginSchema
// ---------------------------------------------------------------------------

pub fn parse_turn_origin(value: &Value) -> Result<TurnOrigin, SchemaIssue> {
    let obj = object(value, &["origin"])?;
    let kind = required_str(obj, "kind", &["origin", "kind"])?;
    let payload = optional_unknown(obj, "payload");
    match kind {
        "user" => Ok(TurnOrigin::User { payload }),
        "cron" => Ok(TurnOrigin::Cron {
            task_id: match optional_str(obj, "taskId", &["origin", "taskId"])? {
                None => None,
                Some(task_id) if task_id.is_empty() => {
                    return Err(issue(&["origin", "taskId"], "taskId: expected a non-empty string"))
                }
                Some(task_id) => Some(task_id),
            },
            payload,
        }),
        "task" => Ok(TurnOrigin::Task {
            task_id: required_non_empty_str(obj, "taskId", &["origin", "taskId"])?,
            payload,
        }),
        "hook" => Ok(TurnOrigin::Hook { payload }),
        "compaction" => Ok(TurnOrigin::Compaction { payload }),
        "side" => Ok(TurnOrigin::Side { payload }),
        "other" => Ok(TurnOrigin::Other { payload }),
        _ => Err(issue(&["origin", "kind"], "kind: invalid discriminated union value")),
    }
}

// ---------------------------------------------------------------------------
// Usage / timing / retry
// ---------------------------------------------------------------------------

pub fn parse_transcript_usage(value: &Value) -> Result<TranscriptUsage, SchemaIssue> {
    let obj = object(value, &["usage"])?;
    Ok(TranscriptUsage {
        input_tokens: optional_number(obj, "inputTokens", &["usage", "inputTokens"])?,
        output_tokens: optional_number(obj, "outputTokens", &["usage", "outputTokens"])?,
        cached_tokens: optional_number(obj, "cachedTokens", &["usage", "cachedTokens"])?,
        cost: optional_number(obj, "cost", &["usage", "cost"])?,
    })
}

pub fn parse_step_usage(value: &Value) -> Result<StepUsage, SchemaIssue> {
    let obj = object(value, &["usage"])?;
    Ok(StepUsage {
        input_other: required_number(obj, "inputOther", &["usage", "inputOther"])?,
        output: required_number(obj, "output", &["usage", "output"])?,
        input_cache_read: required_number(obj, "inputCacheRead", &["usage", "inputCacheRead"])?,
        input_cache_creation: required_number(obj, "inputCacheCreation", &["usage", "inputCacheCreation"])?,
    })
}

pub fn parse_step_timing(value: &Value) -> Result<StepTiming, SchemaIssue> {
    let obj = object(value, &["llmTiming"])?;
    let p = &["llmTiming"];
    Ok(StepTiming {
        llm_first_token_latency_ms: optional_number(obj, "llmFirstTokenLatencyMs", p)?,
        llm_stream_duration_ms: optional_number(obj, "llmStreamDurationMs", p)?,
        llm_request_build_ms: optional_number(obj, "llmRequestBuildMs", p)?,
        llm_server_first_token_ms: optional_number(obj, "llmServerFirstTokenMs", p)?,
        llm_server_decode_ms: optional_number(obj, "llmServerDecodeMs", p)?,
        llm_client_consume_ms: optional_number(obj, "llmClientConsumeMs", p)?,
        llm_client_blocked_ms: optional_number(obj, "llmClientBlockedMs", p)?,
        llm_first_token_offset_ms: optional_number(obj, "llmFirstTokenOffsetMs", p)?,
        llm_last_token_offset_ms: optional_number(obj, "llmLastTokenOffsetMs", p)?,
        llm_window_on_frame_clock: optional_bool(obj, "llmWindowOnFrameClock", p)?,
    })
}

pub fn parse_step_retry(value: &Value) -> Result<StepRetry, SchemaIssue> {
    let obj = object(value, &["retry"])?;
    let p = &["retry"];
    Ok(StepRetry {
        failed_attempt: required_number(obj, "failedAttempt", p)?,
        next_attempt: required_number(obj, "nextAttempt", p)?,
        max_attempts: required_number(obj, "maxAttempts", p)?,
        delay_ms: required_number(obj, "delayMs", p)?,
        error_name: required_str(obj, "errorName", p)?.to_string(),
        error_message: required_str(obj, "errorMessage", p)?.to_string(),
        status_code: optional_number(obj, "statusCode", p)?,
    })
}

// ---------------------------------------------------------------------------
// transcriptUserOriginSchema
// ---------------------------------------------------------------------------

pub fn parse_transcript_skill_activation(value: &Value) -> Result<TranscriptSkillActivation, SchemaIssue> {
    let obj = object(value, &["skillActivations"])?;
    Ok(TranscriptSkillActivation {
        skill_name: required_str(obj, "skillName", &["skillActivations", "skillName"])?.to_string(),
        skill_args: optional_str(obj, "skillArgs", &["skillActivations", "skillArgs"])?,
    })
}

pub fn parse_transcript_user_origin(value: &Value) -> Result<TranscriptUserOrigin, SchemaIssue> {
    let obj = object(value, &["origin"])?;
    match required_str(obj, "kind", &["origin", "kind"])? {
        "user" => Ok(TranscriptUserOrigin::User {
            client_metadata: optional_record_array(obj, "clientMetadata", &["origin", "clientMetadata"])?,
            skill_activations: match obj.get("skillActivations") {
                None => None,
                Some(value) => {
                    let mut out = Vec::new();
                    for entry in array(value, &["origin", "skillActivations"])? {
                        out.push(parse_transcript_skill_activation(entry)?);
                    }
                    Some(out)
                }
            },
        }),
        "skill_activation" => {
            if required_str(obj, "trigger", &["origin", "trigger"])? != "user-slash" {
                return Err(issue(&["origin", "trigger"], "trigger: expected literal 'user-slash'"));
            }
            Ok(TranscriptUserOrigin::SkillActivation {
                trigger: "user-slash",
                skill_name: required_non_empty_str(obj, "skillName", &["origin", "skillName"])?,
                skill_args: optional_str(obj, "skillArgs", &["origin", "skillArgs"])?,
                client_metadata: optional_record_array(obj, "clientMetadata", &["origin", "clientMetadata"])?,
            })
        }
        _ => Err(issue(&["origin", "kind"], "kind: invalid discriminated union value")),
    }
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

pub fn parse_text_frame(value: &Value) -> Result<TextFrame, SchemaIssue> {
    let obj = object(value, &["frame"])?;
    let p = &["frame"];
    if required_str(obj, "kind", p)? != "text" {
        return Err(issue(&["frame", "kind"], "kind: expected literal 'text'"));
    }
    let role = parse_text_frame_role(obj.get("role").unwrap_or(&Value::Null))
        .ok_or_else(|| issue(&["frame", "role"], "role: invalid discriminated union value"))?;
    let origin = match role {
        TextFrameRole::Assistant => match obj.get("origin") {
            // `origin: z.never().optional()` accepts only an absent origin.
            None => None,
            Some(_) => return Err(issue(&["frame", "origin"], "origin: never")),
        },
        TextFrameRole::User => match obj.get("origin") {
            None => None,
            Some(origin) => Some(parse_transcript_user_origin(origin)?),
        },
    };
    Ok(TextFrame {
        kind: "text",
        role,
        frame_id: required_non_empty_str(obj, "frameId", p)?,
        text: required_str(obj, "text", p)?.to_string(),
        attachment_ids: optional_string_array(obj, "attachmentIds", p)?,
        task_id: match optional_str(obj, "taskId", p)? {
            None => None,
            Some(task_id) if task_id.is_empty() => {
                return Err(issue(&["frame", "taskId"], "taskId: expected a non-empty string"))
            }
            Some(task_id) => Some(task_id),
        },
        prompt_ids: optional_string_array(obj, "promptIds", p)?,
        origin,
    })
}

pub fn parse_thinking_frame(value: &Value) -> Result<ThinkingFrame, SchemaIssue> {
    let obj = object(value, &["frame"])?;
    let p = &["frame"];
    if required_str(obj, "kind", p)? != "thinking" {
        return Err(issue(&["frame", "kind"], "kind: expected literal 'thinking'"));
    }
    Ok(ThinkingFrame {
        kind: "thinking",
        frame_id: required_non_empty_str(obj, "frameId", p)?,
        text: required_str(obj, "text", p)?.to_string(),
    })
}

pub fn parse_agent_ref(value: &Value) -> Result<AgentRef, SchemaIssue> {
    let obj = object(value, &["agentRefs"])?;
    Ok(AgentRef {
        agent_id: required_non_empty_str(obj, "agentId", &["agentRefs", "agentId"])?,
        role: match obj.get("role") {
            None => None,
            Some(role) => Some(
                parse_agent_ref_role(role)
                    .ok_or_else(|| issue(&["agentRefs", "role"], "role: invalid enum value"))?,
            ),
        },
    })
}

pub fn parse_tool_frame_progress(value: &Value) -> Result<ToolFrameProgress, SchemaIssue> {
    let obj = object(value, &["progress"])?;
    let p = &["progress"];
    Ok(ToolFrameProgress {
        kind: parse_tool_frame_progress_kind(obj.get("kind").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["progress", "kind"], "kind: invalid enum value"))?,
        text: optional_str(obj, "text", p)?,
        percent: optional_number(obj, "percent", p)?,
        custom_kind: optional_str(obj, "customKind", p)?,
        custom_data: optional_unknown(obj, "customData"),
    })
}

pub fn parse_tool_call_frame(value: &Value) -> Result<ToolCallFrame, SchemaIssue> {
    let obj = object(value, &["frame"])?;
    let p = &["frame"];
    if required_str(obj, "kind", p)? != "tool" {
        return Err(issue(&["frame", "kind"], "kind: expected literal 'tool'"));
    }
    Ok(ToolCallFrame {
        kind: "tool",
        frame_id: required_non_empty_str(obj, "frameId", p)?,
        tool_call_id: required_str(obj, "toolCallId", p)?.to_string(),
        name: required_str(obj, "name", p)?.to_string(),
        view: optional_str(obj, "view", p)?,
        state: parse_tool_frame_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["frame", "state"], "state: invalid enum value"))?,
        input: optional_unknown(obj, "input"),
        output: optional_unknown(obj, "output"),
        display: optional_unknown(obj, "display"),
        error: optional_str(obj, "error", p)?,
        input_text: optional_str(obj, "inputText", p)?,
        progress: match obj.get("progress") {
            None => None,
            Some(progress) => Some(parse_tool_frame_progress(progress)?),
        },
        task_id: match optional_str(obj, "taskId", p)? {
            None => None,
            Some(task_id) if task_id.is_empty() => {
                return Err(issue(&["frame", "taskId"], "taskId: expected a non-empty string"))
            }
            Some(task_id) => Some(task_id),
        },
        approval_id: optional_str(obj, "approvalId", p)?,
        agent_refs: match obj.get("agentRefs") {
            None => None,
            Some(value) => {
                let mut out = Vec::new();
                for entry in array(value, &["frame", "agentRefs"])? {
                    out.push(parse_agent_ref(entry)?);
                }
                Some(out)
            }
        },
    })
}

pub fn parse_interaction(value: &Value) -> Result<TranscriptInteraction, SchemaIssue> {
    let obj = object(value, &["interaction"])?;
    let p = &["interaction"];
    Ok(TranscriptInteraction {
        interaction_id: required_str(obj, "interactionId", p)?.to_string(),
        interaction_kind: parse_interaction_kind(obj.get("interactionKind").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["interaction", "interactionKind"], "interactionKind: invalid enum value"))?,
        tool_call_id: optional_str(obj, "toolCallId", p)?,
        state: parse_interaction_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["interaction", "state"], "state: invalid enum value"))?,
        request: optional_unknown(obj, "request"),
        response: optional_unknown(obj, "response"),
    })
}

pub fn parse_notice_frame(value: &Value) -> Result<NoticeFrame, SchemaIssue> {
    let obj = object(value, &["frame"])?;
    let p = &["frame"];
    if required_str(obj, "kind", p)? != "notice" {
        return Err(issue(&["frame", "kind"], "kind: expected literal 'notice'"));
    }
    Ok(NoticeFrame {
        kind: "notice",
        frame_id: required_non_empty_str(obj, "frameId", p)?,
        level: parse_notice_frame_level(obj.get("level").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["frame", "level"], "level: invalid enum value"))?,
        source: optional_str(obj, "source", p)?,
        message: required_str(obj, "message", p)?.to_string(),
        detail: optional_unknown(obj, "detail"),
    })
}

pub fn parse_transcript_frame(value: &Value) -> Result<TranscriptFrame, SchemaIssue> {
    let obj = object(value, &["frame"])?;
    match required_str(obj, "kind", &["frame", "kind"])? {
        "text" => parse_text_frame(value).map(TranscriptFrame::Text),
        "thinking" => parse_thinking_frame(value).map(TranscriptFrame::Thinking),
        "tool" => parse_tool_call_frame(value).map(TranscriptFrame::Tool),
        "notice" => parse_notice_frame(value).map(TranscriptFrame::Notice),
        _ => Err(issue(&["frame", "kind"], "kind: invalid discriminated union value")),
    }
}

// ---------------------------------------------------------------------------
// transcriptStepSchema / transcriptTurnSchema (and their `.omit` headers)
// ---------------------------------------------------------------------------

fn parse_step_common(value: &Value) -> Result<StepHeader, SchemaIssue> {
    let obj = object(value, &["step"])?;
    let p = &["step"];
    if required_str(obj, "kind", p)? != "step" {
        return Err(issue(&["step", "kind"], "kind: expected literal 'step'"));
    }
    Ok(StepHeader {
        kind: "step",
        step_id: required_non_empty_str(obj, "stepId", p)?,
        turn_id: required_non_empty_str(obj, "turnId", p)?,
        ordinal: required_int(obj, "ordinal", p)?,
        state: parse_step_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["step", "state"], "state: invalid enum value"))?,
        started_at: optional_str(obj, "startedAt", p)?,
        ended_at: optional_str(obj, "endedAt", p)?,
        usage: match obj.get("usage") {
            None => None,
            Some(usage) => Some(parse_step_usage(usage)?),
        },
        finish_reason: optional_str(obj, "finishReason", p)?,
        llm_timing: match obj.get("llmTiming") {
            None => None,
            Some(timing) => Some(parse_step_timing(timing)?),
        },
        retry: match obj.get("retry") {
            None => None,
            Some(retry) => Some(parse_step_retry(retry)?),
        },
        end_reason: optional_str(obj, "endReason", p)?,
        end_message: optional_str(obj, "endMessage", p)?,
    })
}

pub fn parse_step_header(value: &Value) -> Result<StepHeader, SchemaIssue> {
    parse_step_common(value)
}

pub fn parse_transcript_step(value: &Value) -> Result<TranscriptStep, SchemaIssue> {
    let header = parse_step_common(value)?;
    let obj = object(value, &["step"])?;
    let frames_value = obj.get("frames").ok_or_else(|| issue(&["step", "frames"], "frames: required"))?;
    let mut frames = Vec::new();
    for frame in array(frames_value, &["step", "frames"])? {
        frames.push(parse_transcript_frame(frame)?);
    }
    Ok(TranscriptStep {
        kind: header.kind,
        step_id: header.step_id,
        turn_id: header.turn_id,
        ordinal: header.ordinal,
        state: header.state,
        frames,
        started_at: header.started_at,
        ended_at: header.ended_at,
        usage: header.usage,
        finish_reason: header.finish_reason,
        llm_timing: header.llm_timing,
        retry: header.retry,
        end_reason: header.end_reason,
        end_message: header.end_message,
    })
}

fn parse_turn_common(value: &Value) -> Result<TurnHeader, SchemaIssue> {
    let obj = object(value, &["turn"])?;
    let p = &["turn"];
    if required_str(obj, "kind", p)? != "turn" {
        return Err(issue(&["turn", "kind"], "kind: expected literal 'turn'"));
    }
    Ok(TurnHeader {
        kind: "turn",
        turn_id: required_non_empty_str(obj, "turnId", p)?,
        trigger_prompt_id: match obj.get("triggerPromptId") {
            None => None,
            Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
            Some(_) => return Err(issue(&["turn", "triggerPromptId"], "triggerPromptId: expected a non-empty string")),
        },
        ordinal: required_int(obj, "ordinal", p)?,
        state: parse_turn_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["turn", "state"], "state: invalid enum value"))?,
        origin: parse_turn_origin(
            obj.get("origin").ok_or_else(|| issue(&["turn", "origin"], "origin: required"))?,
        )?,
        prompt: optional_str(obj, "prompt", p)?,
        attachment_ids: optional_string_array(obj, "attachmentIds", p)?,
        started_at: optional_str(obj, "startedAt", p)?,
        ended_at: optional_str(obj, "endedAt", p)?,
        usage: match obj.get("usage") {
            None => None,
            Some(usage) => Some(parse_transcript_usage(usage)?),
        },
        duration_ms: optional_number(obj, "durationMs", p)?,
        error: optional_str(obj, "error", p)?,
        wedged: optional_bool(obj, "wedged", p)?,
    })
}

pub fn parse_turn_header(value: &Value) -> Result<TurnHeader, SchemaIssue> {
    parse_turn_common(value)
}

pub fn parse_transcript_turn(value: &Value) -> Result<TranscriptTurn, SchemaIssue> {
    let header = parse_turn_common(value)?;
    let obj = object(value, &["turn"])?;
    let steps_value = obj.get("steps").ok_or_else(|| issue(&["turn", "steps"], "steps: required"))?;
    let mut steps = Vec::new();
    for step in array(steps_value, &["turn", "steps"])? {
        steps.push(parse_transcript_step(step)?);
    }
    Ok(TranscriptTurn {
        kind: header.kind,
        turn_id: header.turn_id,
        trigger_prompt_id: header.trigger_prompt_id,
        ordinal: header.ordinal,
        state: header.state,
        origin: header.origin,
        prompt: header.prompt,
        attachment_ids: header.attachment_ids,
        steps,
        started_at: header.started_at,
        ended_at: header.ended_at,
        usage: header.usage,
        duration_ms: header.duration_ms,
        error: header.error,
        wedged: header.wedged,
    })
}

// ---------------------------------------------------------------------------
// marker / taskref / item
// ---------------------------------------------------------------------------

pub fn parse_transcript_marker(value: &Value) -> Result<TranscriptMarker, SchemaIssue> {
    let obj = object(value, &["item"])?;
    let p = &["item"];
    if required_str(obj, "kind", p)? != "marker" {
        return Err(issue(&["item", "kind"], "kind: expected literal 'marker'"));
    }
    Ok(TranscriptMarker {
        kind: "marker",
        marker_id: required_str(obj, "markerId", p)?.to_string(),
        marker: required_str(obj, "marker", p)?.to_string(),
        payload: optional_unknown(obj, "payload"),
        at: optional_str(obj, "at", p)?,
    })
}

pub fn parse_transcript_task_ref(value: &Value) -> Result<TranscriptTaskRef, SchemaIssue> {
    let obj = object(value, &["item"])?;
    let p = &["item"];
    if required_str(obj, "kind", p)? != "taskref" {
        return Err(issue(&["item", "kind"], "kind: expected literal 'taskref'"));
    }
    Ok(TranscriptTaskRef {
        kind: "taskref",
        ref_id: required_str(obj, "refId", p)?.to_string(),
        task_id: required_non_empty_str(obj, "taskId", p)?,
        at: optional_str(obj, "at", p)?,
    })
}

pub fn parse_transcript_item(value: &Value) -> Result<TranscriptItem, SchemaIssue> {
    let obj = object(value, &["item"])?;
    match required_str(obj, "kind", &["item", "kind"])? {
        "turn" => parse_transcript_turn(value).map(TranscriptItem::Turn),
        "marker" => parse_transcript_marker(value).map(TranscriptItem::Marker),
        "taskref" => parse_transcript_task_ref(value).map(TranscriptItem::TaskRef),
        _ => Err(issue(&["item", "kind"], "kind: invalid discriminated union value")),
    }
}

// ---------------------------------------------------------------------------
// transcriptTaskSchema / attachmentSchema / transcriptPromptSchema
// ---------------------------------------------------------------------------

pub fn parse_transcript_task(value: &Value) -> Result<TranscriptTask, SchemaIssue> {
    let obj = object(value, &["task"])?;
    let p = &["task"];
    Ok(TranscriptTask {
        task_id: required_non_empty_str(obj, "taskId", p)?,
        kind: parse_task_kind(obj.get("kind").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["task", "kind"], "kind: invalid enum value"))?,
        state: parse_task_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["task", "state"], "state: invalid enum value"))?,
        detached: required_bool(obj, "detached", p)?,
        description: optional_str(obj, "description", p)?,
        agent_id: match optional_str(obj, "agentId", p)? {
            None => None,
            Some(agent_id) if agent_id.is_empty() => {
                return Err(issue(&["task", "agentId"], "agentId: expected a non-empty string"))
            }
            Some(agent_id) => Some(agent_id),
        },
        output_tail: required_str(obj, "outputTail", p)?.to_string(),
        started_at: optional_str(obj, "startedAt", p)?,
        ended_at: optional_str(obj, "endedAt", p)?,
        result_summary: optional_str(obj, "resultSummary", p)?,
        error: optional_str(obj, "error", p)?,
        state_reason: optional_str(obj, "stateReason", p)?,
        usage: match obj.get("usage") {
            None => None,
            Some(usage) => Some(parse_step_usage(usage)?),
        },
        model: optional_str(obj, "model", p)?,
        thinking_effort: optional_str(obj, "thinkingEffort", p)?,
    })
}

pub fn parse_attachment_source(value: &Value) -> Result<AttachmentSource, SchemaIssue> {
    let obj = object(value, &["source"])?;
    match required_str(obj, "kind", &["source", "kind"])? {
        "url" => Ok(AttachmentSource::Url { url: required_str(obj, "url", &["source", "url"])?.to_string() }),
        "file" => Ok(AttachmentSource::File {
            file_id: required_str(obj, "fileId", &["source", "fileId"])?.to_string(),
        }),
        "session_media" => Ok(AttachmentSource::SessionMedia {
            file_id: required_str(obj, "fileId", &["source", "fileId"])?.to_string(),
        }),
        _ => Err(issue(&["source", "kind"], "kind: invalid discriminated union value")),
    }
}

pub fn parse_attachment(value: &Value) -> Result<TranscriptAttachment, SchemaIssue> {
    let obj = object(value, &["attachment"])?;
    let p = &["attachment"];
    Ok(TranscriptAttachment {
        attachment_id: required_str(obj, "attachmentId", p)?.to_string(),
        media_type: required_str(obj, "mediaType", p)?.to_string(),
        name: optional_str(obj, "name", p)?,
        size: match obj.get("size") {
            None => None,
            Some(number) => match number.as_f64() {
                Some(n) if n.fract() == 0.0 && (I64_LOWER_INCLUSIVE..I64_UPPER_EXCLUSIVE).contains(&n) => Some(n as i64),
                _ => return Err(issue(&["attachment", "size"], "size: expected an integer representable as i64")),
            },
        },
        source: match obj.get("source") {
            None => None,
            Some(source) => Some(parse_attachment_source(source)?),
        },
        placeholder: optional_str(obj, "placeholder", p)?,
    })
}

pub fn parse_transcript_prompt(value: &Value) -> Result<TranscriptPrompt, SchemaIssue> {
    let obj = object(value, &["prompt"])?;
    let p = &["prompt"];
    Ok(TranscriptPrompt {
        prompt_id: required_str(obj, "promptId", p)?.to_string(),
        status: parse_prompt_status(obj.get("status").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["prompt", "status"], "status: invalid enum value"))?,
        user_message_id: optional_str(obj, "userMessageId", p)?,
        content: optional_unknown(obj, "content"),
        client_metadata: optional_record_array(obj, "clientMetadata", p)?,
        created_at: required_str(obj, "createdAt", p)?.to_string(),
        finished_at: optional_str(obj, "finishedAt", p)?,
        steered_at: optional_str(obj, "steeredAt", p)?,
    })
}

// ---------------------------------------------------------------------------
// agentTranscriptSnapshotSchema
// ---------------------------------------------------------------------------

pub fn parse_agent_transcript_snapshot(value: &Value) -> Result<AgentTranscriptSnapshot, SchemaIssue> {
    let obj = object(value, &["snapshot"])?;
    let p = &["snapshot"];
    let mut items = Vec::new();
    for item in array(obj.get("items").ok_or_else(|| issue(&["snapshot", "items"], "items: required"))?, &["snapshot", "items"])? {
        items.push(parse_transcript_item(item)?);
    }
    let mut tasks = Vec::new();
    for task in array(obj.get("tasks").ok_or_else(|| issue(&["snapshot", "tasks"], "tasks: required"))?, &["snapshot", "tasks"])? {
        tasks.push(parse_transcript_task(task)?);
    }
    let mut interactions = Vec::new();
    for entry in array_of_defaulted(obj, "interactions", p)? {
        interactions.push(parse_interaction(entry)?);
    }
    let mut attachments = Vec::new();
    for entry in array_of_defaulted(obj, "attachments", p)? {
        attachments.push(parse_attachment(entry)?);
    }
    let mut prompts = Vec::new();
    for entry in array_of_defaulted(obj, "prompts", p)? {
        prompts.push(parse_transcript_prompt(entry)?);
    }
    Ok(AgentTranscriptSnapshot {
        items,
        tasks,
        interactions,
        attachments,
        prompts,
        has_more_older: optional_bool(obj, "hasMoreOlder", p)?,
    })
}

/// A `z.array(...).default([])` channel: absent yields an empty slice.
fn array_of_defaulted<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
    path: &[&str],
) -> Result<&'a [Value], SchemaIssue> {
    match obj.get(key) {
        None => Ok(&[]),
        Some(value) => Ok(array(value, path)?.as_slice()),
    }
}

// ---------------------------------------------------------------------------
// appendTargetSchema / transcriptOperationSchema / transcriptOpBatchSchema
// ---------------------------------------------------------------------------

pub fn parse_append_target(value: &Value) -> Result<AppendTarget, SchemaIssue> {
    let obj = object(value, &["target"])?;
    match required_str(obj, "type", &["target", "type"])? {
        "frame" => Ok(AppendTarget::Frame {
            turn_id: required_non_empty_str(obj, "turnId", &["target", "turnId"])?,
            step_id: required_non_empty_str(obj, "stepId", &["target", "stepId"])?,
            frame_id: required_non_empty_str(obj, "frameId", &["target", "frameId"])?,
        }),
        "task" => Ok(AppendTarget::Task {
            task_id: required_non_empty_str(obj, "taskId", &["target", "taskId"])?,
        }),
        _ => Err(issue(&["target", "type"], "type: invalid discriminated union value")),
    }
}

pub fn parse_transcript_operation(value: &Value) -> Result<TranscriptOperation, SchemaIssue> {
    use crate::packages::transcript::src::ops::operation as op;

    let obj = object(value, &["op"])?;
    match required_str(obj, "op", &["op"])? {
        "reset" => Ok(TranscriptOperation::Reset(op::ResetOp {
            op: "reset",
            agent_id: required_non_empty_str(obj, "agentId", &["agentId"])?,
            snapshot: parse_agent_transcript_snapshot(
                obj.get("snapshot").ok_or_else(|| issue(&["snapshot"], "snapshot: required"))?,
            )?,
        })),
        "turn.upsert" => Ok(TranscriptOperation::TurnUpsert(op::TurnUpsertOp {
            op: "turn.upsert",
            turn: parse_turn_header(obj.get("turn").ok_or_else(|| issue(&["turn"], "turn: required"))?)?,
        })),
        "step.upsert" => Ok(TranscriptOperation::StepUpsert(op::StepUpsertOp {
            op: "step.upsert",
            turn_id: required_non_empty_str(obj, "turnId", &["turnId"])?,
            step: parse_step_header(obj.get("step").ok_or_else(|| issue(&["step"], "step: required"))?)?,
        })),
        "frame.upsert" => Ok(TranscriptOperation::FrameUpsert(op::FrameUpsertOp {
            op: "frame.upsert",
            turn_id: required_non_empty_str(obj, "turnId", &["turnId"])?,
            step_id: required_non_empty_str(obj, "stepId", &["stepId"])?,
            frame: parse_transcript_frame(obj.get("frame").ok_or_else(|| issue(&["frame"], "frame: required"))?)?,
        })),
        "append" => {
            let offset = required_int(obj, "offset", &["offset"])?;
            if offset < 0.0 {
                return Err(issue(&["offset"], "offset: expected a nonnegative integer"));
            }
            Ok(TranscriptOperation::Append(op::AppendOp {
                op: "append",
                target: parse_append_target(obj.get("target").ok_or_else(|| issue(&["target"], "target: required"))?)?,
                offset,
                text: required_str(obj, "text", &["text"])?.to_string(),
            }))
        }
        "marker.upsert" => Ok(TranscriptOperation::MarkerUpsert(op::MarkerUpsertOp {
            op: "marker.upsert",
            item: parse_transcript_marker(obj.get("item").ok_or_else(|| issue(&["item"], "item: required"))?)?,
            before_turn: optional_int(obj, "beforeTurn", &["beforeTurn"])?,
        })),
        "taskref.upsert" => Ok(TranscriptOperation::TaskRefUpsert(op::TaskRefUpsertOp {
            op: "taskref.upsert",
            item: parse_transcript_task_ref(obj.get("item").ok_or_else(|| issue(&["item"], "item: required"))?)?,
            before_turn: optional_int(obj, "beforeTurn", &["beforeTurn"])?,
        })),
        "task.upsert" => Ok(TranscriptOperation::TaskUpsert(op::TaskUpsertOp {
            op: "task.upsert",
            task: parse_transcript_task(obj.get("task").ok_or_else(|| issue(&["task"], "task: required"))?)?,
        })),
        "interaction.upsert" => Ok(TranscriptOperation::InteractionUpsert(op::InteractionUpsertOp {
            op: "interaction.upsert",
            interaction: parse_interaction(
                obj.get("interaction").ok_or_else(|| issue(&["interaction"], "interaction: required"))?,
            )?,
        })),
        "attachment.upsert" => Ok(TranscriptOperation::AttachmentUpsert(op::AttachmentUpsertOp {
            op: "attachment.upsert",
            attachment: parse_attachment(
                obj.get("attachment").ok_or_else(|| issue(&["attachment"], "attachment: required"))?,
            )?,
        })),
        "prompt.upsert" => Ok(TranscriptOperation::PromptUpsert(op::PromptUpsertOp {
            op: "prompt.upsert",
            prompt: parse_transcript_prompt(obj.get("prompt").ok_or_else(|| issue(&["prompt"], "prompt: required"))?)?,
        })),
        "items.remove" => Ok(TranscriptOperation::ItemsRemove(op::ItemsRemoveOp {
            op: "items.remove",
            ids: optional_string_array(obj, "ids", &["ids"])?.ok_or_else(|| issue(&["ids"], "ids: required"))?,
        })),
        _ => Err(issue(&["op"], "op: invalid discriminated union value")),
    }
}

pub fn parse_transcript_op_batch(value: &Value) -> Result<TranscriptOpBatch, SchemaIssue> {
    let obj = object(value, &["batch"])?;
    let ops_value = obj.get("ops").ok_or_else(|| issue(&["batch", "ops"], "ops: required"))?;
    let mut ops = Vec::new();
    for op in array(ops_value, &["batch", "ops"])? {
        ops.push(parse_transcript_operation(op)?);
    }
    Ok(TranscriptOpBatch {
        agent_id: required_non_empty_str(obj, "agentId", &["batch", "agentId"])?,
        ops,
    })
}

// ---------------------------------------------------------------------------
// grade / seq / grade spec / subscribe payload
// ---------------------------------------------------------------------------

pub fn parse_transcript_grade(value: &Value) -> Option<TranscriptGrade> {
    TranscriptGrade::parse(value.as_str()?)
}

/// `z.record(z.string(), transcriptGradeSchema)`.
pub fn parse_transcript_grade_spec(value: &Value) -> Option<TranscriptGradeSpec> {
    let obj = value.as_object()?;
    let mut spec = TranscriptGradeSpec::new();
    for (key, grade) in obj {
        spec.insert(key.clone(), Some(parse_transcript_grade(grade)?));
    }
    Some(spec)
}

/// `z.number().int().nonnegative()`; values outside `i64` are not representable.
pub fn parse_transcript_seq(value: &Value) -> Option<i64> {
    is_non_negative_int(value)
}

/// Decoded `transcriptSubscribeV2PayloadSchema` value.
#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptSubscribeV2Payload {
    pub session_id: String,
    pub transcript: TranscriptGradeSpec,
    pub transcript_since: Option<BTreeMap<String, i64>>,
}

pub fn parse_transcript_subscribe_v2_payload(value: &Value) -> Result<TranscriptSubscribeV2Payload, SchemaIssue> {
    let obj = object(value, &["payload"])?;
    let transcript = parse_transcript_grade_spec(
        obj.get("transcript").ok_or_else(|| issue(&["transcript"], "transcript: required"))?,
    )
    .ok_or_else(|| issue(&["transcript"], "transcript: invalid grade spec"))?;
    let transcript_since = match obj.get("transcript_since") {
        None => None,
        Some(Value::Object(entries)) => {
            let mut since = BTreeMap::new();
            for (agent, seq) in entries {
                let seq = parse_transcript_seq(seq)
                    .ok_or_else(|| issue(&["transcript_since"], "transcript_since: expected nonnegative integer"))?;
                since.insert(agent.clone(), seq);
            }
            Some(since)
        }
        Some(_) => return Err(issue(&["transcript_since"], "transcript_since: expected object")),
    };
    Ok(TranscriptSubscribeV2Payload {
        session_id: required_non_empty_str(obj, "session_id", &["session_id"])?,
        transcript,
        transcript_since,
    })
}

// ---------------------------------------------------------------------------
// transcriptQuerySchema (`.superRefine(...)`)
// ---------------------------------------------------------------------------

pub const QUERY_PAGE_SIZE_MIN: i64 = 1;
pub const QUERY_PAGE_SIZE_MAX: i64 = 100;
pub const BEFORE_AFTER_TURN_EXCLUSIVE_MESSAGE: &str = "before_turn and after_turn are mutually exclusive";
pub const AGENT_ID_NOT_PLAIN_MESSAGE: &str = "agent_id must be a plain agent id (no path separators)";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptQuery {
    pub agent_id: AgentId,
    pub before_turn: Option<String>,
    pub after_turn: Option<String>,
    pub page_size: Option<i64>,
}

/// The `superRefine` rules, run only after the base object validates.
pub fn transcript_query_issues(query: &TranscriptQuery) -> Vec<SchemaIssue> {
    let mut issues = Vec::new();
    if query.before_turn.is_some() && query.after_turn.is_some() {
        issues.push(SchemaIssue::new("custom", BEFORE_AFTER_TURN_EXCLUSIVE_MESSAGE, vec!["before_turn".into()]));
    }
    if !is_plain_agent_id(&query.agent_id) {
        issues.push(SchemaIssue::new("custom", AGENT_ID_NOT_PLAIN_MESSAGE, vec!["agent_id".into()]));
    }
    issues
}

pub fn parse_transcript_query(value: &Value) -> Result<TranscriptQuery, Vec<SchemaIssue>> {
    let Some(obj) = value.as_object() else {
        return Err(vec![issue(&[], "expected object")]);
    };
    let mut issues = Vec::new();
    let agent_id = match obj.get("agent_id") {
        Some(agent_id) => match validate_non_empty_id(agent_id) {
            Ok(agent_id) => Some(agent_id),
            Err(error) => {
                issues.push(SchemaIssue::new(&error.code, "agent_id: expected a non-empty string", vec!["agent_id".into()]));
                None
            }
        },
        None => {
            issues.push(issue(&["agent_id"], "agent_id: required"));
            None
        }
    };
    let before_turn = match obj.get("before_turn") {
        None => None,
        Some(value) => match validate_non_empty_id(value) {
            Ok(text) => Some(text),
            Err(_) => {
                issues.push(issue(&["before_turn"], "before_turn: expected a non-empty string"));
                None
            }
        },
    };
    let after_turn = match obj.get("after_turn") {
        None => None,
        Some(value) => match validate_non_empty_id(value) {
            Ok(text) => Some(text),
            Err(_) => {
                issues.push(issue(&["after_turn"], "after_turn: expected a non-empty string"));
                None
            }
        },
    };
    let page_size = match obj.get("page_size") {
        None => None,
        Some(value) => match value.as_f64() {
            Some(n)
                if n.fract() == 0.0
                    && (QUERY_PAGE_SIZE_MIN as f64..=QUERY_PAGE_SIZE_MAX as f64).contains(&n) =>
            {
                Some(n as i64)
            }
            _ => {
                issues.push(issue(&["page_size"], "page_size: expected an integer between 1 and 100"));
                None
            }
        },
    };
    if !issues.is_empty() {
        return Err(issues);
    }
    let query = TranscriptQuery { agent_id: agent_id.unwrap_or_default(), before_turn, after_turn, page_size };
    let issues = transcript_query_issues(&query);
    if issues.is_empty() {
        Ok(query)
    } else {
        Err(issues)
    }
}

// ---------------------------------------------------------------------------
// agentDescriptorSchema / transcriptResponseSchema / catch-up
// ---------------------------------------------------------------------------

pub fn parse_agent_descriptor(value: &Value) -> Result<AgentDescriptor, SchemaIssue> {
    let obj = object(value, &["agent"])?;
    let p = &["agent"];
    Ok(AgentDescriptor {
        agent_id: required_non_empty_str(obj, "agentId", p)?,
        r#type: match obj.get("type") {
            None => None,
            Some(kind) => Some(
                parse_agent_descriptor_type(kind)
                    .ok_or_else(|| issue(&["agent", "type"], "type: invalid enum value"))?,
            ),
        },
        parent_agent_id: match optional_str(obj, "parentAgentId", p)? {
            None => None,
            Some(agent_id) if agent_id.is_empty() => {
                return Err(issue(&["agent", "parentAgentId"], "parentAgentId: expected a non-empty string"))
            }
            Some(agent_id) => Some(agent_id),
        },
        label: optional_str(obj, "label", p)?,
        created_at: optional_str(obj, "createdAt", p)?,
        disposed_at: optional_str(obj, "disposedAt", p)?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptResponse {
    pub agent_id: AgentId,
    pub items: Vec<TranscriptItem>,
    pub has_more: bool,
    pub tasks: Vec<TranscriptTask>,
    pub interactions: Vec<TranscriptInteraction>,
    pub attachments: Vec<TranscriptAttachment>,
    pub prompts: Vec<TranscriptPrompt>,
    pub agents: Vec<AgentDescriptor>,
    pub pending_interactions: Vec<String>,
    pub seq: Option<i64>,
}

pub fn parse_transcript_response(value: &Value) -> Result<TranscriptResponse, SchemaIssue> {
    let obj = object(value, &["response"])?;
    let mut items = Vec::new();
    for item in array(obj.get("items").ok_or_else(|| issue(&["items"], "items: required"))?, &["items"])? {
        items.push(parse_transcript_item(item)?);
    }
    let mut tasks = Vec::new();
    for task in array(obj.get("tasks").ok_or_else(|| issue(&["tasks"], "tasks: required"))?, &["tasks"])? {
        tasks.push(parse_transcript_task(task)?);
    }
    let mut interactions = Vec::new();
    for entry in array_of_defaulted(obj, "interactions", &["interactions"])? {
        interactions.push(parse_interaction(entry)?);
    }
    let mut attachments = Vec::new();
    for entry in array_of_defaulted(obj, "attachments", &["attachments"])? {
        attachments.push(parse_attachment(entry)?);
    }
    let mut prompts = Vec::new();
    for entry in array_of_defaulted(obj, "prompts", &["prompts"])? {
        prompts.push(parse_transcript_prompt(entry)?);
    }
    let mut agents = Vec::new();
    for agent in array(obj.get("agents").ok_or_else(|| issue(&["agents"], "agents: required"))?, &["agents"])? {
        agents.push(parse_agent_descriptor(agent)?);
    }
    let pending_interactions = string_array(
        obj.get("pending_interactions").ok_or_else(|| issue(&["pending_interactions"], "pending_interactions: required"))?,
        &["pending_interactions"],
    )?;
    let seq = match obj.get("seq") {
        None => None,
        Some(seq) => Some(parse_transcript_seq(seq).ok_or_else(|| issue(&["seq"], "seq: expected nonnegative integer"))?),
    };
    Ok(TranscriptResponse {
        agent_id: required_non_empty_str(obj, "agent_id", &["agent_id"])?,
        items,
        has_more: required_bool(obj, "has_more", &["has_more"])?,
        tasks,
        interactions,
        attachments,
        prompts,
        agents,
        pending_interactions,
        seq,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptOpsBatch {
    pub seq: i64,
    pub ops: Vec<TranscriptOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptOpsCatchupResponse {
    pub agent_id: AgentId,
    pub batches: Vec<TranscriptOpsBatch>,
    pub latest_seq: i64,
    pub complete: bool,
}

pub fn parse_transcript_ops_catchup_response(value: &Value) -> Result<TranscriptOpsCatchupResponse, SchemaIssue> {
    let obj = object(value, &["response"])?;
    let mut batches = Vec::new();
    for batch in array(obj.get("batches").ok_or_else(|| issue(&["batches"], "batches: required"))?, &["batches"])? {
        let batch = object(batch, &["batches"])?;
        let mut ops = Vec::new();
        for op in array(batch.get("ops").ok_or_else(|| issue(&["batches", "ops"], "ops: required"))?, &["batches", "ops"])? {
            ops.push(parse_transcript_operation(op)?);
        }
        batches.push(TranscriptOpsBatch {
            seq: parse_transcript_seq(batch.get("seq").ok_or_else(|| issue(&["batches", "seq"], "seq: required"))?)
                .ok_or_else(|| issue(&["batches", "seq"], "seq: expected nonnegative integer"))?,
            ops,
        });
    }
    Ok(TranscriptOpsCatchupResponse {
        agent_id: required_non_empty_str(obj, "agent_id", &["agent_id"])?,
        batches,
        latest_seq: parse_transcript_seq(
            obj.get("latest_seq").ok_or_else(|| issue(&["latest_seq"], "latest_seq: required"))?,
        )
        .ok_or_else(|| issue(&["latest_seq"], "latest_seq: expected nonnegative integer"))?,
        complete: required_bool(obj, "complete", &["complete"])?,
    })
}

// ---------------------------------------------------------------------------
// user messages / plan reads
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptUserMessage {
    pub turn_id: TurnId,
    pub ordinal: f64,
    pub state: TurnState,
    pub origin: TurnOrigin,
    pub prompt: String,
    pub attachment_ids: Option<Vec<String>>,
    pub started_at: Option<String>,
}

pub fn parse_transcript_user_message(value: &Value) -> Result<TranscriptUserMessage, SchemaIssue> {
    let obj = object(value, &["message"])?;
    let p = &["message"];
    Ok(TranscriptUserMessage {
        turn_id: required_non_empty_str(obj, "turn_id", p)?,
        ordinal: required_int(obj, "ordinal", p)?,
        state: parse_turn_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["message", "state"], "state: invalid enum value"))?,
        origin: parse_turn_origin(
            obj.get("origin").ok_or_else(|| issue(&["message", "origin"], "origin: required"))?,
        )?,
        prompt: required_str(obj, "prompt", p)?.to_string(),
        attachment_ids: optional_string_array(obj, "attachment_ids", p)?,
        started_at: optional_str(obj, "started_at", p)?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptUserMessagesAgent {
    pub agent_id: AgentId,
    pub messages: Vec<TranscriptUserMessage>,
    pub attachments: Vec<TranscriptAttachment>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptUserMessagesResponse {
    pub agents: Vec<TranscriptUserMessagesAgent>,
}

pub fn parse_transcript_user_messages_response(value: &Value) -> Result<TranscriptUserMessagesResponse, SchemaIssue> {
    let obj = object(value, &["response"])?;
    let mut agents = Vec::new();
    for agent in array(obj.get("agents").ok_or_else(|| issue(&["agents"], "agents: required"))?, &["agents"])? {
        let agent = object(agent, &["agents"])?;
        let mut messages = Vec::new();
        for message in array(agent.get("messages").ok_or_else(|| issue(&["agents", "messages"], "messages: required"))?, &["agents", "messages"])? {
            messages.push(parse_transcript_user_message(message)?);
        }
        let mut attachments = Vec::new();
        for entry in array_of_defaulted(agent, "attachments", &["agents", "attachments"])? {
            attachments.push(parse_attachment(entry)?);
        }
        agents.push(TranscriptUserMessagesAgent {
            agent_id: required_non_empty_str(agent, "agent_id", &["agents", "agent_id"])?,
            messages,
            attachments,
        });
    }
    Ok(TranscriptUserMessagesResponse { agents })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptPlanReview {
    pub state: String,
    pub selected_option: Option<String>,
    pub feedback: Option<String>,
}

pub fn parse_transcript_plan_review(value: &Value) -> Result<TranscriptPlanReview, SchemaIssue> {
    let obj = object(value, &["review"])?;
    let p = &["review"];
    Ok(TranscriptPlanReview {
        state: parse_plan_review_state(obj.get("state").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["review", "state"], "state: invalid enum value"))?,
        selected_option: optional_str(obj, "selected_option", p)?,
        feedback: optional_str(obj, "feedback", p)?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptPlanOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptPlanEntry {
    pub tool_call_id: String,
    pub turn_id: TurnId,
    pub source: String,
    pub plan: String,
    pub path: Option<String>,
    pub options: Option<Vec<TranscriptPlanOption>>,
    pub review: Option<TranscriptPlanReview>,
}

pub fn parse_transcript_plan_entry(value: &Value) -> Result<TranscriptPlanEntry, SchemaIssue> {
    let obj = object(value, &["plan"])?;
    let p = &["plan"];
    Ok(TranscriptPlanEntry {
        tool_call_id: required_str(obj, "tool_call_id", p)?.to_string(),
        turn_id: required_non_empty_str(obj, "turn_id", p)?,
        source: parse_plan_entry_source(obj.get("source").unwrap_or(&Value::Null))
            .ok_or_else(|| issue(&["plan", "source"], "source: invalid enum value"))?,
        plan: required_str(obj, "plan", p)?.to_string(),
        path: optional_str(obj, "path", p)?,
        options: match obj.get("options") {
            None => None,
            Some(value) => {
                let mut out = Vec::new();
                for entry in array(value, &["plan", "options"])? {
                    let entry = object(entry, &["plan", "options"])?;
                    out.push(TranscriptPlanOption {
                        label: required_str(entry, "label", &["plan", "options", "label"])?.to_string(),
                        description: optional_str(entry, "description", &["plan", "options", "description"])?,
                    });
                }
                Some(out)
            }
        },
        review: match obj.get("review") {
            None => None,
            Some(review) => Some(parse_transcript_plan_review(review)?),
        },
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptPlanResponse {
    pub agent_id: AgentId,
    pub plans: Vec<TranscriptPlanEntry>,
}

pub fn parse_transcript_plan_response(value: &Value) -> Result<TranscriptPlanResponse, SchemaIssue> {
    let obj = object(value, &["response"])?;
    let mut plans = Vec::new();
    for plan in array(obj.get("plans").ok_or_else(|| issue(&["plans"], "plans: required"))?, &["plans"])? {
        plans.push(parse_transcript_plan_entry(plan)?);
    }
    Ok(TranscriptPlanResponse {
        agent_id: required_non_empty_str(obj, "agent_id", &["agent_id"])?,
        plans,
    })
}

// ---------------------------------------------------------------------------
// transcriptResetPayloadSchema / transcriptOpsPayloadSchema
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptResetPayload {
    pub agent_id: AgentId,
    pub snapshot: AgentTranscriptSnapshot,
    pub has_more_older: bool,
    pub seq: Option<i64>,
}

pub fn parse_transcript_reset_payload(value: &Value) -> Result<TranscriptResetPayload, SchemaIssue> {
    let obj = object(value, &["payload"])?;
    Ok(TranscriptResetPayload {
        agent_id: required_non_empty_str(obj, "agent_id", &["agent_id"])?,
        snapshot: parse_agent_transcript_snapshot(
            obj.get("snapshot").ok_or_else(|| issue(&["snapshot"], "snapshot: required"))?,
        )?,
        has_more_older: required_bool(obj, "has_more_older", &["has_more_older"])?,
        seq: match obj.get("seq") {
            None => None,
            Some(seq) => Some(
                parse_transcript_seq(seq).ok_or_else(|| issue(&["seq"], "seq: expected nonnegative integer"))?,
            ),
        },
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptOpsPayload {
    pub agent_id: AgentId,
    pub ops: Vec<TranscriptOperation>,
    pub seq: Option<i64>,
}

pub fn parse_transcript_ops_payload(value: &Value) -> Result<TranscriptOpsPayload, SchemaIssue> {
    let obj = object(value, &["payload"])?;
    let mut ops = Vec::new();
    for op in array(obj.get("ops").ok_or_else(|| issue(&["ops"], "ops: required"))?, &["ops"])? {
        ops.push(parse_transcript_operation(op)?);
    }
    Ok(TranscriptOpsPayload {
        agent_id: required_non_empty_str(obj, "agent_id", &["agent_id"])?,
        ops,
        seq: match obj.get("seq") {
            None => None,
            Some(seq) => Some(
                parse_transcript_seq(seq).ok_or_else(|| issue(&["seq"], "seq: expected nonnegative integer"))?,
            ),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn text_frame_value(role: &str, origin: Option<Value>) -> Value {
        let mut frame = json!({
            "kind": "text",
            "frameId": "t1.1.f1",
            "role": role,
            "text": "hi",
        });
        if let Some(origin) = origin {
            frame["origin"] = origin;
        }
        frame
    }

    fn turn_value() -> Value {
        json!({
            "kind": "turn",
            "turnId": "t1",
            "ordinal": 1,
            "state": "completed",
            "origin": { "kind": "user" },
            "steps": [{
                "kind": "step",
                "stepId": "t1.1",
                "turnId": "t1",
                "ordinal": 1,
                "state": "completed",
                "frames": [{ "kind": "thinking", "frameId": "t1.1.f1", "text": "hmm" }]
            }]
        })
    }

    #[core::prelude::v1::test]
    fn plain_agent_id_accepts_slug_and_ulid_shapes() {
        for plain in ["main", "sub-1", "agent.v2", "01HF7YAT31J7SMRT1QXGJWKR8D", "a_b", ".hidden"] {
            assert!(is_plain_agent_id(plain), "{plain} should be plain");
        }
        let long = "x".repeat(200);
        for hostile in [
            ".", "..", "a/b", "a\\b", "a b", "a\0b", "é", long.as_str(),
        ] {
            assert!(!is_plain_agent_id(hostile), "{hostile:?} should be rejected");
        }
        assert!(is_plain_agent_id(&"x".repeat(128)));
        assert!(!is_plain_agent_id(&"x".repeat(129)));
    }

    #[core::prelude::v1::test]
    fn id_schemas_require_non_empty_strings() {
        assert_eq!(parse_turn_id(&json!("t1")), Some("t1".to_string()));
        assert_eq!(parse_turn_id(&json!("")), None);
        assert_eq!(parse_step_id(&json!(3)), None);
        assert_eq!(parse_frame_id(&json!("f")), Some("f".to_string()));
        assert_eq!(parse_task_id(&json!("")), None);
        assert_eq!(parse_agent_id(&json!("main")), Some("main".to_string()));
    }

    #[core::prelude::v1::test]
    fn turn_origin_union_covers_every_kind() {
        assert_eq!(parse_turn_origin(&json!({ "kind": "user" })).unwrap(), TurnOrigin::User { payload: None });
        assert_eq!(
            parse_turn_origin(&json!({ "kind": "user", "payload": null })).unwrap(),
            TurnOrigin::User { payload: Some(Value::Null) }
        );
        assert_eq!(
            parse_turn_origin(&json!({ "kind": "cron", "taskId": "job1", "payload": { "x": 1 } })).unwrap(),
            TurnOrigin::Cron { task_id: Some("job1".into()), payload: Some(json!({ "x": 1 })) }
        );
        assert_eq!(
            parse_turn_origin(&json!({ "kind": "cron" })).unwrap(),
            TurnOrigin::Cron { task_id: None, payload: None }
        );
        assert!(parse_turn_origin(&json!({ "kind": "task" })).is_err());
        assert_eq!(
            parse_turn_origin(&json!({ "kind": "task", "taskId": "t1" })).unwrap(),
            TurnOrigin::Task { task_id: "t1".into(), payload: None }
        );
        assert!(matches!(parse_turn_origin(&json!({ "kind": "hook" })).unwrap(), TurnOrigin::Hook { .. }));
        assert!(matches!(parse_turn_origin(&json!({ "kind": "compaction" })).unwrap(), TurnOrigin::Compaction { .. }));
        assert!(matches!(parse_turn_origin(&json!({ "kind": "side" })).unwrap(), TurnOrigin::Side { .. }));
        assert!(matches!(parse_turn_origin(&json!({ "kind": "other" })).unwrap(), TurnOrigin::Other { .. }));
        assert!(parse_turn_origin(&json!({ "kind": "bogus" })).is_err());
        assert!(parse_turn_origin(&json!({ "kind": "cron", "taskId": "" })).is_err());
        assert!(parse_turn_origin(&json!({ "kind": "cron", "taskId": null })).is_err());
    }

    #[core::prelude::v1::test]
    fn text_frame_accepts_origin_only_on_user_role() {
        let user = parse_text_frame(&text_frame_value("user", Some(json!({ "kind": "user" })))).unwrap();
        assert_eq!(user.role, TextFrameRole::User);
        assert_eq!(
            user.origin,
            Some(TranscriptUserOrigin::User { client_metadata: None, skill_activations: None })
        );
        let assistant = parse_text_frame(&text_frame_value("assistant", None)).unwrap();
        assert_eq!(assistant.role, TextFrameRole::Assistant);
        assert_eq!(assistant.origin, None);
        assert!(parse_text_frame(&text_frame_value("assistant", Some(json!({ "kind": "user" })))).is_err());
        assert!(parse_text_frame(&text_frame_value("assistant", Some(Value::Null))).is_err());
        assert!(parse_text_frame(&text_frame_value("user", Some(Value::Null))).is_err());
        assert!(parse_text_frame(&text_frame_value("bogus", None)).is_err());

        let mut wrong_kind = text_frame_value("user", None);
        wrong_kind["kind"] = json!("thinking");
        assert!(parse_text_frame(&wrong_kind).is_err());
    }

    #[core::prelude::v1::test]
    fn user_origin_requires_user_slash_skill_activation() {
        let origin = parse_transcript_user_origin(&json!({
            "kind": "skill_activation",
            "trigger": "user-slash",
            "skillName": "review",
            "skillArgs": "strict"
        }))
        .unwrap();
        assert_eq!(
            origin,
            TranscriptUserOrigin::SkillActivation {
                trigger: "user-slash",
                skill_name: "review".into(),
                skill_args: Some("strict".into()),
                client_metadata: None
            }
        );
        assert!(parse_transcript_user_origin(&json!({ "kind": "skill_activation", "trigger": "auto", "skillName": "x" })).is_err());
        assert!(parse_transcript_user_origin(&json!({ "kind": "skill_activation", "trigger": "user-slash", "skillName": "" })).is_err());
        let user = parse_transcript_user_origin(&json!({
            "kind": "user",
            "clientMetadata": [{ "a": 1 }],
            "skillActivations": [{ "skillName": "s" }]
        }))
        .unwrap();
        assert_eq!(
            user,
            TranscriptUserOrigin::User {
                client_metadata: Some(vec![json!({ "a": 1 })]),
                skill_activations: Some(vec![TranscriptSkillActivation { skill_name: "s".into(), skill_args: None }])
            }
        );
        assert!(parse_transcript_user_origin(&json!({ "kind": "user", "clientMetadata": [1] })).is_err());
    }

    #[core::prelude::v1::test]
    fn turn_and_step_parse_the_full_shape() {
        let turn = parse_transcript_turn(&turn_value()).unwrap();
        assert_eq!(turn.kind, "turn");
        assert_eq!(turn.turn_id, "t1");
        assert_eq!(turn.steps.len(), 1);
        assert_eq!(turn.steps[0].frames.len(), 1);
        assert!(matches!(&turn.steps[0].frames[0], TranscriptFrame::Thinking(_)));

        let mut broken = turn_value();
        broken["steps"][0]["state"] = json!("bogus");
        assert!(parse_transcript_turn(&broken).is_err());

        let mut broken = turn_value();
        broken["kind"] = json!("marker");
        assert!(parse_transcript_turn(&broken).is_err());

        let mut broken = turn_value();
        broken["ordinal"] = json!(1.5);
        assert!(parse_transcript_turn(&broken).is_err());

        let mut broken = turn_value();
        let _ = broken.as_object_mut().unwrap().remove("steps");
        assert!(parse_transcript_turn(&broken).is_err());
    }

    #[core::prelude::v1::test]
    fn header_schemas_omit_steps_and_frames() {
        let mut turn = turn_value();
        let _ = turn.as_object_mut().unwrap().remove("steps");
        let header = parse_turn_header(&turn).unwrap();
        assert_eq!(header.turn_id, "t1");

        let step = json!({
            "kind": "step",
            "stepId": "t1.1",
            "turnId": "t1",
            "ordinal": 1,
            "state": "running"
        });
        let header = parse_step_header(&step).unwrap();
        assert_eq!(header.step_id, "t1.1");

        let with_frames = json!({
            "kind": "step",
            "stepId": "t1.1",
            "turnId": "t1",
            "ordinal": 1,
            "state": "running",
            "frames": []
        });
        assert!(parse_transcript_step(&with_frames).is_ok());
    }

    #[core::prelude::v1::test]
    fn snapshot_defaults_late_added_entity_channels() {
        let snapshot = parse_agent_transcript_snapshot(&json!({ "items": [], "tasks": [] })).unwrap();
        assert_eq!(snapshot.interactions, vec![]);
        assert_eq!(snapshot.attachments, vec![]);
        assert_eq!(snapshot.prompts, vec![]);
        assert_eq!(snapshot.has_more_older, None);
        assert!(parse_agent_transcript_snapshot(&json!({ "items": [] })).is_err());
        assert!(parse_agent_transcript_snapshot(&json!({ "items": [], "tasks": [], "prompts": [{ "promptId": "p" }] })).is_err());
    }

    #[core::prelude::v1::test]
    fn tool_frame_preserves_unknown_fields() {
        let frame = parse_tool_call_frame(&json!({
            "kind": "tool",
            "frameId": "t1.1.c1",
            "toolCallId": "c1",
            "name": "Bash",
            "state": "running",
            "input": null,
            "progress": { "kind": "progress", "percent": 50, "customData": null }
        }))
        .unwrap();
        assert_eq!(frame.input, Some(Value::Null));
        assert_eq!(frame.output, None);
        let progress = frame.progress.unwrap();
        assert_eq!(progress.percent, Some(50.0));
        assert_eq!(progress.custom_data, Some(Value::Null));
        assert!(parse_tool_call_frame(&json!({
            "kind": "tool", "frameId": "f", "toolCallId": "c", "name": "n", "state": "nope"
        }))
        .is_err());
        assert!(parse_tool_call_frame(&json!({
            "kind": "tool", "frameId": "f", "toolCallId": "c", "name": "n", "state": "done", "error": null
        }))
        .is_err());
    }

    #[core::prelude::v1::test]
    fn operations_roundtrip_every_kind() {
        let ops = [
            json!({ "op": "reset", "agentId": "main", "snapshot": { "items": [], "tasks": [], "interactions": [], "attachments": [], "prompts": [], "hasMoreOlder": true } }),
            json!({ "op": "turn.upsert", "turn": turn_value() }),
            json!({ "op": "step.upsert", "turnId": "t1", "step": { "kind": "step", "stepId": "t1.1", "turnId": "t1", "ordinal": 1, "state": "running", "frames": [], "usage": { "inputOther": 1, "output": 2, "inputCacheRead": 3, "inputCacheCreation": 4 }, "retry": { "failedAttempt": 1, "nextAttempt": 2, "maxAttempts": 3, "delayMs": 500, "errorName": "RateLimit", "errorMessage": "slow down", "statusCode": 429 } } }),
            json!({ "op": "frame.upsert", "turnId": "t1", "stepId": "t1.1", "frame": { "kind": "tool", "frameId": "t1.1.c1", "toolCallId": "c1", "name": "Bash", "state": "running", "progress": { "kind": "progress", "percent": 50 } } }),
            json!({ "op": "append", "target": { "type": "frame", "turnId": "t1", "stepId": "t1.1", "frameId": "t1.1.f1" }, "offset": 0, "text": "abc" }),
            json!({ "op": "append", "target": { "type": "task", "taskId": "task1" }, "offset": 3, "text": "!" }),
            json!({ "op": "marker.upsert", "item": { "kind": "marker", "markerId": "m1", "marker": "goal" } }),
            json!({ "op": "taskref.upsert", "item": { "kind": "taskref", "refId": "r1", "taskId": "task1" }, "beforeTurn": 2 }),
            json!({ "op": "task.upsert", "task": { "taskId": "task1", "kind": "shell", "state": "running", "detached": false, "outputTail": "" } }),
            json!({ "op": "interaction.upsert", "interaction": { "interactionId": "appr-1", "interactionKind": "approval", "toolCallId": "c1", "state": "pending" } }),
            json!({ "op": "attachment.upsert", "attachment": { "attachmentId": "att_1", "mediaType": "image/png", "source": { "kind": "file", "fileId": "f1" } } }),
            json!({ "op": "prompt.upsert", "prompt": { "promptId": "p1", "status": "completed", "createdAt": "2026-07-22T00:00:00.000Z" } }),
            json!({ "op": "items.remove", "ids": ["t1"] }),
        ];
        for op in ops {
            let parsed = parse_transcript_operation(&op);
            assert!(parsed.is_ok(), "failed for {op}: {parsed:?}");
        }
        assert!(parse_transcript_operation(&json!({ "op": "append", "target": { "type": "task", "taskId": "t" }, "offset": -1, "text": "" })).is_err());
        assert!(parse_transcript_operation(&json!({ "op": "append", "target": { "type": "task", "taskId": "t" }, "offset": 1.5, "text": "" })).is_err());
        assert!(parse_transcript_operation(&json!({ "op": "bogus" })).is_err());
        assert!(parse_transcript_operation(&json!({ "op": "items.remove" })).is_err());

        let batch = parse_transcript_op_batch(&json!({
            "agentId": "main",
            "ops": [{ "op": "items.remove", "ids": [] }]
        }))
        .unwrap();
        assert_eq!(batch.agent_id, "main");
        assert_eq!(batch.ops.len(), 1);
    }

    #[core::prelude::v1::test]
    fn transcript_query_refines_cross_field_rules() {
        assert!(parse_transcript_query(&json!({ "agent_id": "main" })).is_ok());
        assert!(parse_transcript_query(&json!({ "agent_id": "main", "page_size": 100 })).is_ok());
        for bad in [json!(0), json!(101), json!(1.5), json!("10")] {
            assert!(parse_transcript_query(&json!({ "agent_id": "main", "page_size": bad })).is_err());
        }
        let conflicting =
            parse_transcript_query(&json!({ "agent_id": "main", "before_turn": "t1", "after_turn": "t2" })).unwrap_err();
        assert_eq!(conflicting[0].message, BEFORE_AFTER_TURN_EXCLUSIVE_MESSAGE);
        assert_eq!(conflicting[0].path, vec!["before_turn".to_string()]);
        for hostile in ["../main", "..\\main", "..", "a/b", "a\\b", ".", "a\0b"] {
            let issues = parse_transcript_query(&json!({ "agent_id": hostile })).unwrap_err();
            assert!(
                issues.iter().any(|i| i.message == AGENT_ID_NOT_PLAIN_MESSAGE),
                "{hostile:?} should be rejected"
            );
        }
        let long = "x".repeat(200);
        assert!(parse_transcript_query(&json!({ "agent_id": long })).is_err());
        assert!(parse_transcript_query(&json!({ "agent_id": "sub-1" })).is_ok());
        assert!(parse_transcript_query(&json!({ "agent_id": "01HF7YAT31J7SMRT1QXGJWKR8D" })).is_ok());
        // A base-object failure suppresses the superRefine rules, as in zod.
        let issues = parse_transcript_query(&json!({ "before_turn": "t1", "after_turn": "t2" })).unwrap_err();
        assert!(issues.iter().all(|i| i.code != "custom"));
    }

    #[core::prelude::v1::test]
    fn subscribe_payload_validates_grade_map_and_cursors() {
        let payload = parse_transcript_subscribe_v2_payload(&json!({
            "session_id": "s1",
            "transcript": { "*": "turn", "main": "delta" },
            "transcript_since": { "main": 5 }
        }))
        .unwrap();
        assert_eq!(payload.session_id, "s1");
        assert_eq!(payload.transcript.get("main"), Some(&Some(TranscriptGrade::Delta)));
        assert_eq!(payload.transcript_since.unwrap().get("main"), Some(&5));
        assert!(parse_transcript_subscribe_v2_payload(&json!({ "transcript": {} })).is_err());
        assert!(parse_transcript_subscribe_v2_payload(&json!({ "session_id": "s1" })).is_err());
        assert!(parse_transcript_subscribe_v2_payload(&json!({ "session_id": "s1", "transcript": { "*": "bogus" } })).is_err());
        assert!(parse_transcript_subscribe_v2_payload(&json!({ "session_id": "s1", "transcript": {}, "transcript_since": { "main": -1 } })).is_err());
        assert!(parse_transcript_subscribe_v2_payload(&json!({ "session_id": "s1", "transcript": {}, "transcript_since": { "main": 1.5 } })).is_err());
        assert_eq!(parse_transcript_seq(&json!(3)), Some(3));
        assert_eq!(parse_transcript_seq(&json!(-1)), None);
        assert_eq!(parse_transcript_seq(&json!(1.5)), None);
    }

    #[core::prelude::v1::test]
    fn response_and_catchup_shapes() {
        let response = parse_transcript_response(&json!({
            "agent_id": "main",
            "items": [],
            "has_more": false,
            "tasks": [],
            "interactions": [],
            "attachments": [],
            "agents": [{ "agentId": "main", "type": "main" }],
            "pending_interactions": [],
        }))
        .unwrap();
        assert_eq!(response.agents[0].r#type.as_deref(), Some("main"));
        assert_eq!(response.prompts, vec![]);
        assert!(parse_transcript_response(&json!({ "agent_id": "main", "items": [], "tasks": [], "agents": [], "pending_interactions": [] })).is_err());
        assert!(parse_transcript_response(&json!({ "agent_id": "main", "items": [], "has_more": false, "tasks": [], "agents": [{ "agentId": "main", "type": "bogus" }], "pending_interactions": [] })).is_err());

        let catchup = parse_transcript_ops_catchup_response(&json!({
            "agent_id": "main",
            "batches": [{ "seq": 3, "ops": [{ "op": "items.remove", "ids": [] }] }],
            "latest_seq": 5,
            "complete": false,
        }))
        .unwrap();
        assert_eq!(catchup.batches[0].seq, 3);
        assert_eq!(catchup.latest_seq, 5);
        assert!(parse_transcript_ops_catchup_response(&json!({ "agent_id": "main", "batches": [], "complete": false })).is_err());
    }

    #[core::prelude::v1::test]
    fn user_message_and_plan_reads() {
        let response = parse_transcript_user_messages_response(&json!({
            "agents": [{
                "agent_id": "main",
                "messages": [{ "turn_id": "t1", "ordinal": 1, "state": "completed", "origin": { "kind": "user" }, "prompt": "hi" }]
            }]
        }))
        .unwrap();
        assert_eq!(response.agents[0].attachments, vec![]);
        assert!(parse_transcript_user_messages_response(&json!({
            "agents": [{ "agent_id": "main", "messages": [{ "turn_id": "t1", "ordinal": 1, "state": "completed", "origin": { "kind": "user" } }] }]
        }))
        .is_err());

        let plans = parse_transcript_plan_response(&json!({
            "agent_id": "main",
            "plans": [{
                "tool_call_id": "c1",
                "turn_id": "t1",
                "source": "interaction",
                "plan": "step 1",
                "options": [{ "label": "Approve", "description": "ship it" }],
                "review": { "state": "approved", "selected_option": "Approve" }
            }]
        }))
        .unwrap();
        assert_eq!(plans.plans[0].review.as_ref().unwrap().state, "approved");
        assert!(parse_transcript_plan_response(&json!({ "agent_id": "main", "plans": [{ "tool_call_id": "c1", "turn_id": "t1", "source": "bogus", "plan": "x" }] })).is_err());
        assert!(parse_transcript_plan_response(&json!({ "agent_id": "main", "plans": [{ "tool_call_id": "c1", "turn_id": "t1", "source": "display", "plan": "x", "review": { "state": "nope" } }] })).is_err());
    }

    #[core::prelude::v1::test]
    fn reset_and_ops_payloads_keep_seq_optional() {
        let reset = parse_transcript_reset_payload(&json!({
            "agent_id": "main", "snapshot": { "items": [], "tasks": [] }, "has_more_older": false
        }))
        .unwrap();
        assert_eq!(reset.seq, None);
        let ops = parse_transcript_ops_payload(&json!({
            "agent_id": "main", "ops": [{ "op": "items.remove", "ids": [] }], "seq": 7
        }))
        .unwrap();
        assert_eq!(ops.seq, Some(7));
        assert!(parse_transcript_ops_payload(&json!({ "agent_id": "main", "ops": [], "seq": -1 })).is_err());
    }

    #[core::prelude::v1::test]
    fn enum_tables_cover_the_ts_unions() {
        assert_eq!(TURN_STATES.len(), 5);
        assert_eq!(STEP_STATES.len(), 4);
        assert_eq!(TASK_STATES.len(), 6);
        assert_eq!(PROMPT_STATUSES.len(), 6);
        assert_eq!(INTERACTION_STATES.len(), 6);
        assert_eq!(TRANSCRIPT_GRADES.len(), 4);
        assert_eq!(parse_turn_state(&json!("queued")), Some(TurnState::Queued));
        assert_eq!(parse_turn_state(&json!("nope")), None);
        assert_eq!(parse_task_state(&json!("timed_out")), Some(TaskState::TimedOut));
        assert_eq!(parse_prompt_status(&json!("aborted")), Some(TranscriptPromptStatus::Aborted));
        assert_eq!(parse_interaction_state(&json!("dismissed")), Some(InteractionState::Dismissed));
        assert_eq!(parse_tool_frame_progress_kind(&json!("custom")), Some(ToolFrameProgressKind::Custom));
        assert_eq!(parse_notice_frame_level(&json!("warning")), Some(NoticeFrameLevel::Warning));
        assert_eq!(parse_agent_ref_role(&json!("member")), Some(AgentRefRole::Member));
        assert_eq!(TranscriptGrade::parse("delta"), Some(TranscriptGrade::Delta));
    }
}
