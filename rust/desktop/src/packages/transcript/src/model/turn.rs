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

impl TurnOrigin {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::User { .. } => "user",
            Self::Cron { .. } => "cron",
            Self::Task { .. } => "task",
            Self::Hook { .. } => "hook",
            Self::Compaction { .. } => "compaction",
            Self::Side { .. } => "side",
            Self::Other { .. } => "other",
        }
    }

    pub fn payload(&self) -> Option<&Value> {
        match self {
            Self::User { payload }
            | Self::Cron { payload, .. }
            | Self::Task { payload, .. }
            | Self::Hook { payload }
            | Self::Compaction { payload }
            | Self::Side { payload }
            | Self::Other { payload } => payload.as_ref(),
        }
    }

    pub fn task_id(&self) -> Option<&TaskId> {
        match self {
            Self::Cron { task_id, .. } => task_id.as_ref(),
            Self::Task { task_id, .. } => Some(task_id),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl TurnState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Running,
    Completed,
    Interrupted,
    Failed,
}

impl StepState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Interrupted => "interrupted",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "interrupted" => Some(Self::Interrupted),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::{
        StepRetry, StepState, StepTiming, StepUsage, TranscriptStep, TranscriptTurn,
        TranscriptUsage, TurnOrigin, TurnState, TS_SOURCE,
    };

    #[core::prelude::v1::test]
    fn turn_state_round_trips_every_variant() {
        let all = [
            TurnState::Queued,
            TurnState::Running,
            TurnState::Completed,
            TurnState::Failed,
            TurnState::Cancelled,
        ];
        for state in all {
            assert_eq!(TurnState::parse(state.as_str()), Some(state));
        }
        assert_eq!(TurnState::parse("aborted"), None);
        assert_eq!(TurnState::Queued.as_str(), "queued");
        assert_eq!(TurnState::Cancelled.as_str(), "cancelled");
    }

    #[core::prelude::v1::test]
    fn step_state_round_trips_every_variant() {
        let all = [
            StepState::Running,
            StepState::Completed,
            StepState::Interrupted,
            StepState::Failed,
        ];
        for state in all {
            assert_eq!(StepState::parse(state.as_str()), Some(state));
        }
        assert_eq!(StepState::parse("cancelled"), None);
        assert_eq!(StepState::Interrupted.as_str(), "interrupted");
    }

    #[core::prelude::v1::test]
    fn turn_origin_kind_matches_ts_discriminant() {
        assert_eq!(TurnOrigin::User { payload: None }.kind(), "user");
        assert_eq!(
            TurnOrigin::Cron { task_id: Some("job1".into()), payload: None }.kind(),
            "cron"
        );
        assert_eq!(TurnOrigin::Task { task_id: "t1".into(), payload: None }.kind(), "task");
        assert_eq!(TurnOrigin::Hook { payload: None }.kind(), "hook");
        assert_eq!(TurnOrigin::Compaction { payload: None }.kind(), "compaction");
        assert_eq!(TurnOrigin::Side { payload: None }.kind(), "side");
        assert_eq!(TurnOrigin::Other { payload: None }.kind(), "other");
    }

    #[core::prelude::v1::test]
    fn turn_origin_exposes_optional_fields() {
        let cron = TurnOrigin::Cron { task_id: Some("job1".into()), payload: None };
        assert_eq!(cron.task_id(), Some(&"job1".to_string()));
        assert_eq!(cron.payload(), None);
        let task = TurnOrigin::Task { task_id: "t1".into(), payload: None };
        assert_eq!(task.task_id(), Some(&"t1".to_string()));
        assert_eq!(TurnOrigin::User { payload: None }.task_id(), None);
    }

    #[core::prelude::v1::test]
    fn turn_and_step_shapes_match_ts_optionality() {
        let usage = TranscriptUsage { input_tokens: Some(1.0), ..Default::default() };
        assert_eq!(usage.output_tokens, None);
        let step = TranscriptStep {
            kind: "step",
            step_id: "t0.0".into(),
            turn_id: "t0".into(),
            ordinal: 0.0,
            state: StepState::Completed,
            frames: Vec::new(),
            started_at: None,
            ended_at: None,
            usage: Some(StepUsage::default()),
            finish_reason: None,
            llm_timing: Some(StepTiming::default()),
            retry: Some(StepRetry {
                failed_attempt: 1.0,
                next_attempt: 2.0,
                max_attempts: 3.0,
                delay_ms: 500.0,
                error_name: "RateLimit".into(),
                error_message: "slow down".into(),
                status_code: Some(429.0),
            }),
            end_reason: None,
            end_message: None,
        };
        assert_eq!(step.kind, "step");
        assert_eq!(step.retry.as_ref().unwrap().status_code, Some(429.0));
        let turn = TranscriptTurn {
            kind: "turn",
            turn_id: "t0".into(),
            trigger_prompt_id: None,
            ordinal: 0.0,
            state: TurnState::Running,
            origin: TurnOrigin::User { payload: None },
            prompt: None,
            attachment_ids: Some(vec!["a1".into()]),
            steps: vec![step],
            started_at: None,
            ended_at: None,
            usage: None,
            duration_ms: None,
            error: None,
            wedged: None,
        };
        assert_eq!(turn.kind, "turn");
        assert_eq!(turn.steps.len(), 1);
        assert_eq!(TS_SOURCE, "packages/transcript/src/model/turn.ts");
    }
}