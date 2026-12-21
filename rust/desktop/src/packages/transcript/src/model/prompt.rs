//! Port of packages/transcript/src/model/prompt.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::PromptId;
use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/model/prompt.ts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptPromptStatus {
    Running,
    Queued,
    Blocked,
    Completed,
    Failed,
    Aborted,
}

impl TranscriptPromptStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Queued => "queued",
            Self::Blocked => "blocked",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptPrompt {
    pub prompt_id: PromptId,
    pub status: TranscriptPromptStatus,
    pub user_message_id: Option<String>,
    pub content: Option<Value>,
    pub client_metadata: Option<Vec<Value>>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub steered_at: Option<String>,
}