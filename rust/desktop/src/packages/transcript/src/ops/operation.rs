//! Port of `packages/transcript/src/ops/operation.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::transcript::src::model::attachment::TranscriptAttachment;
use crate::packages::transcript::src::model::frame::TranscriptFrame;
use crate::packages::transcript::src::model::ids::{AgentId, FrameId, StepId, TaskId, TurnId};
use crate::packages::transcript::src::model::interaction::TranscriptInteraction;
use crate::packages::transcript::src::model::item::{TranscriptItem, TranscriptMarker, TranscriptTaskRef};
use crate::packages::transcript::src::model::prompt::TranscriptPrompt;
use crate::packages::transcript::src::model::task::TranscriptTask;
use crate::packages::transcript::src::model::turn::{
    StepRetry, StepState, StepTiming, StepUsage, TranscriptStep, TranscriptTurn, TranscriptUsage,
    TurnOrigin, TurnState,
};

pub const TS_SOURCE: &str = "packages/transcript/src/ops/operation.ts";
pub const TS_LINES: usize = 126;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ResetOp", "interface"),
    ("TurnUpsertOp", "interface"),
    ("StepUpsertOp", "interface"),
    ("FrameUpsertOp", "interface"),
    ("AppendOp", "interface"),
    ("MarkerUpsertOp", "interface"),
    ("TaskRefUpsertOp", "interface"),
    ("TaskUpsertOp", "interface"),
    ("InteractionUpsertOp", "interface"),
    ("AttachmentUpsertOp", "interface"),
    ("PromptUpsertOp", "interface"),
    ("ItemsRemoveOp", "interface"),
    ("TranscriptOpBatch", "interface"),
    ("AgentTranscriptSnapshot", "interface"),
    ("AppliedOps", "interface"),
    ("TranscriptChangeEvent", "interface"),
    ("TurnHeader", "type"),
    ("StepHeader", "type"),
    ("AppendTarget", "type"),
    ("TranscriptOperation", "type"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct TurnHeader {
    pub kind: &'static str,
    pub turn_id: TurnId,
    pub trigger_prompt_id: Option<String>,
    pub ordinal: f64,
    pub state: TurnState,
    pub origin: TurnOrigin,
    pub prompt: Option<String>,
    pub attachment_ids: Option<Vec<String>>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub usage: Option<TranscriptUsage>,
    pub duration_ms: Option<f64>,
    pub error: Option<String>,
    pub wedged: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepHeader {
    pub kind: &'static str,
    pub step_id: StepId,
    pub turn_id: TurnId,
    pub ordinal: f64,
    pub state: StepState,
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
pub struct ResetOp {
    pub op: &'static str,
    pub agent_id: AgentId,
    pub snapshot: AgentTranscriptSnapshot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnUpsertOp {
    pub op: &'static str,
    pub turn: TurnHeader,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepUpsertOp {
    pub op: &'static str,
    pub turn_id: TurnId,
    pub step: StepHeader,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameUpsertOp {
    pub op: &'static str,
    pub turn_id: TurnId,
    pub step_id: StepId,
    pub frame: TranscriptFrame,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppendTarget {
    Frame { turn_id: TurnId, step_id: StepId, frame_id: FrameId },
    Task { task_id: TaskId },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppendOp {
    pub op: &'static str,
    pub target: AppendTarget,
    pub offset: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkerUpsertOp {
    pub op: &'static str,
    pub item: TranscriptMarker,
    pub before_turn: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRefUpsertOp {
    pub op: &'static str,
    pub item: TranscriptTaskRef,
    pub before_turn: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskUpsertOp {
    pub op: &'static str,
    pub task: TranscriptTask,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InteractionUpsertOp {
    pub op: &'static str,
    pub interaction: TranscriptInteraction,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentUpsertOp {
    pub op: &'static str,
    pub attachment: TranscriptAttachment,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PromptUpsertOp {
    pub op: &'static str,
    pub prompt: TranscriptPrompt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemsRemoveOp {
    pub op: &'static str,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptOperation {
    Reset(ResetOp),
    TurnUpsert(TurnUpsertOp),
    StepUpsert(StepUpsertOp),
    FrameUpsert(FrameUpsertOp),
    Append(AppendOp),
    MarkerUpsert(MarkerUpsertOp),
    TaskRefUpsert(TaskRefUpsertOp),
    TaskUpsert(TaskUpsertOp),
    InteractionUpsert(InteractionUpsertOp),
    AttachmentUpsert(AttachmentUpsertOp),
    PromptUpsert(PromptUpsertOp),
    ItemsRemove(ItemsRemoveOp),
}

impl TranscriptOperation {
    pub fn op_name(&self) -> &'static str {
        match self {
            Self::Reset(_) => "reset",
            Self::TurnUpsert(_) => "turn.upsert",
            Self::StepUpsert(_) => "step.upsert",
            Self::FrameUpsert(_) => "frame.upsert",
            Self::Append(_) => "append",
            Self::MarkerUpsert(_) => "marker.upsert",
            Self::TaskRefUpsert(_) => "taskref.upsert",
            Self::TaskUpsert(_) => "task.upsert",
            Self::InteractionUpsert(_) => "interaction.upsert",
            Self::AttachmentUpsert(_) => "attachment.upsert",
            Self::PromptUpsert(_) => "prompt.upsert",
            Self::ItemsRemove(_) => "items.remove",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptOpBatch {
    pub agent_id: AgentId,
    pub ops: Vec<TranscriptOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentTranscriptSnapshot {
    pub items: Vec<TranscriptItem>,
    pub tasks: Vec<TranscriptTask>,
    pub interactions: Vec<TranscriptInteraction>,
    pub attachments: Vec<TranscriptAttachment>,
    pub prompts: Vec<TranscriptPrompt>,
    pub has_more_older: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppendGap {
    pub target: AppendTarget,
    pub expected: f64,
    pub got: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppliedOps {
    pub accepted: Vec<TranscriptOperation>,
    pub gap: Option<AppendGap>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptChangeEvent {
    pub agent_id: AgentId,
    pub ops: Vec<TranscriptOperation>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn operation_kinds_and_optional_fields_match_ts_shape() {
        let remove = ItemsRemoveOp { op: "items.remove", ids: vec!["m1".into()] };
        let operation = TranscriptOperation::ItemsRemove(remove);
        assert_eq!(operation.op_name(), "items.remove");

        let target = AppendTarget::Frame {
            turn_id: "t1".into(),
            step_id: "t1.1".into(),
            frame_id: "t1.1.f1".into(),
        };
        let append = TranscriptOperation::Append(AppendOp {
            op: "append",
            target: target.clone(),
            offset: 3.0,
            text: "abc".into(),
        });
        assert_eq!(append.op_name(), "append");
        match &append {
            TranscriptOperation::Append(op) => {
                assert_eq!(op.offset, 3.0);
                assert_eq!(op.target, target);
            }
            _ => panic!("wrong variant"),
        }

        let marker = MarkerUpsertOp {
            op: "marker.upsert",
            item: TranscriptMarker {
                kind: "marker",
                marker_id: "m1".into(),
                marker: "undo".into(),
                payload: None,
                at: None,
            },
            before_turn: None,
        };
        assert_eq!(marker.before_turn, None);

        let task_ref = TaskRefUpsertOp {
            op: "taskref.upsert",
            item: TranscriptTaskRef {
                kind: "taskref",
                ref_id: "r1".into(),
                task_id: "task1".into(),
                at: None,
            },
            before_turn: Some(2.0),
        };
        assert_eq!(task_ref.before_turn, Some(2.0));

        let batch = TranscriptOpBatch {
            agent_id: "agent".into(),
            ops: vec![operation, append],
        };
        assert_eq!(batch.ops.len(), 2);
        let applied = AppliedOps {
            accepted: batch.ops.clone(),
            gap: Some(AppendGap { target, expected: 4.0, got: 3.0 }),
        };
        assert_eq!(applied.gap.unwrap().got, 3.0);
    }
}