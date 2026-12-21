//! Port of packages/transcript/src/model/frame.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::{AgentId, AttachmentId, FrameId, InteractionId, TaskId};
use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/model/frame.ts";

pub use super::interaction::{InteractionKind, InteractionState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameRef {
    pub target: &'static str,
    pub frame_id: FrameId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptSkillActivation {
    pub skill_name: String,
    pub skill_args: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptUserOrigin {
    User {
        client_metadata: Option<Vec<Value>>,
        skill_activations: Option<Vec<TranscriptSkillActivation>>,
    },
    SkillActivation {
        trigger: &'static str,
        skill_name: String,
        skill_args: Option<String>,
        client_metadata: Option<Vec<Value>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFrameRole {
    Assistant,
    User,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextFrame {
    pub kind: &'static str,
    pub role: TextFrameRole,
    pub frame_id: FrameId,
    pub text: String,
    pub attachment_ids: Option<Vec<AttachmentId>>,
    pub task_id: Option<TaskId>,
    pub prompt_ids: Option<Vec<String>>,
    pub origin: Option<TranscriptUserOrigin>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThinkingFrame {
    pub kind: &'static str,
    pub frame_id: FrameId,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolFrameState {
    Running,
    Done,
    Error,
}

impl ToolFrameState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolFrameProgressKind {
    Stdout,
    Stderr,
    Progress,
    Status,
    Custom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolFrameProgress {
    pub kind: ToolFrameProgressKind,
    pub text: Option<String>,
    pub percent: Option<f64>,
    pub custom_kind: Option<String>,
    pub custom_data: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentRefRole {
    Child,
    Member,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRef {
    pub agent_id: AgentId,
    pub role: Option<AgentRefRole>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolCallFrame {
    pub kind: &'static str,
    pub frame_id: FrameId,
    pub tool_call_id: String,
    pub name: String,
    pub view: Option<String>,
    pub state: ToolFrameState,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub display: Option<Value>,
    pub error: Option<String>,
    pub input_text: Option<String>,
    pub progress: Option<ToolFrameProgress>,
    pub task_id: Option<TaskId>,
    pub approval_id: Option<InteractionId>,
    pub agent_refs: Option<Vec<AgentRef>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeFrameLevel {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoticeFrame {
    pub kind: &'static str,
    pub frame_id: FrameId,
    pub level: NoticeFrameLevel,
    pub source: Option<String>,
    pub message: String,
    pub detail: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptFrame {
    Text(TextFrame),
    Thinking(ThinkingFrame),
    Tool(ToolCallFrame),
    Notice(NoticeFrame),
}

impl TranscriptFrame {
    pub fn frame_id(&self) -> &str {
        match self {
            TranscriptFrame::Text(f) => &f.frame_id,
            TranscriptFrame::Thinking(f) => &f.frame_id,
            TranscriptFrame::Tool(f) => &f.frame_id,
            TranscriptFrame::Notice(f) => &f.frame_id,
        }
    }
}