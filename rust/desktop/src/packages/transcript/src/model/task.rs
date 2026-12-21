//! Port of packages/transcript/src/model/task.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::{AgentId, TaskId};
use super::turn::StepUsage;

pub const TS_SOURCE: &str = "packages/transcript/src/model/task.ts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Shell,
    Subagent,
    Tool,
    Other,
}

impl TaskKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Shell => "shell",
            Self::Subagent => "subagent",
            Self::Tool => "tool",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Completed,
    Failed,
    TimedOut,
    Killed,
    Lost,
}

impl TaskState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
            Self::Killed => "killed",
            Self::Lost => "lost",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptTask {
    pub task_id: TaskId,
    pub kind: TaskKind,
    pub state: TaskState,
    pub detached: bool,
    pub description: Option<String>,
    pub agent_id: Option<AgentId>,
    pub output_tail: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub result_summary: Option<String>,
    pub error: Option<String>,
    pub state_reason: Option<String>,
    pub usage: Option<StepUsage>,
    pub model: Option<String>,
    pub thinking_effort: Option<String>,
}