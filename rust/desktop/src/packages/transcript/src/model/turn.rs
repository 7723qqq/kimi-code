//! Port of packages/transcript/src/model/turn.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::frame::TranscriptFrame;
use super::ids::{AttachmentId, StepId, TaskId, TurnId};
use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/model/turn.ts";

#[derive(Clone, Debug, PartialEq)]
pub enum TurnOrigin {
    User { payload: Option<Value> },
    Cron { task_id: Option<TaskId>, payload: Option<Value> },
    Task { task_id: TaskId, payload: Option<Value> },
    Hook { payload: Option<Value> },
    Compaction { payload: Option<Value> },
    Side { payload: Option<Value> },
    Other { payload: Option<Value> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Running,
    Completed,
    Interrupted,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptUsage {
    pub input_tokens: Option<f64>,
    pub output_tokens: Option<f64>,
    pub cached_tokens: Option<f64>,
    pub cost: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepUsage {
    pub input_other: f64,
    pub output: f64,
    pub input_cache_read: f64,
    pub input_cache_creation: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepTiming {
    pub llm_first_token_latency_ms: Option<f64>,
    pub llm_stream_duration_ms: Option<f64>,
    pub llm_request_build_ms: Option<f64>,
    pub llm_server_first_token_ms: Option<f64>,
    pub llm_server_decode_ms: Option<f64>,
    pub llm_client_consume_ms: Option<f64>,
    pub llm_client_blocked_ms: Option<f64>,
    pub llm_first_token_offset_ms: Option<f64>,
    pub llm_last_token_offset_ms: Option<f64>,
    pub llm_window_on_frame_clock: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepRetry {
    pub failed_attempt: f64,
    pub next_attempt: f64,
    pub max_attempts: f64,
    pub delay_ms: f64,
    pub error_name: String,
    pub error_message: String,
    pub status_code: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptStep {
    pub kind: &'static str,
    pub step_id: StepId,
    pub turn_id: TurnId,
    pub ordinal: f64,
    pub state: StepState,
    pub frames: Vec<TranscriptFrame>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub usage: Option<StepUsage>,
    pub finish_reason: Option<String>,
    pub llm_timing: Option<StepTiming>,
    pub retry: Option<StepRetry>,
    pub end_reason: Option<String>,
    pub end_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptTurn {
    pub kind: &'static str,
    pub turn_id: TurnId,
    pub trigger_prompt_id: Option<String>,
    pub ordinal: f64,
    pub state: TurnState,
    pub origin: TurnOrigin,
    pub prompt: Option<String>,
    pub attachment_ids: Option<Vec<AttachmentId>>,
    pub steps: Vec<TranscriptStep>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub usage: Option<TranscriptUsage>,
    pub duration_ms: Option<f64>,
    pub error: Option<String>,
    pub wedged: Option<bool>,
}