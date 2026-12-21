//! Port of packages/transcript/src/model/interaction.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::ids::InteractionId;
use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/model/interaction.ts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionKind {
    Approval,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionState {
    Pending,
    Approved,
    Rejected,
    Cancelled,
    Answered,
    Dismissed,
}

impl InteractionState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
            Self::Answered => "answered",
            Self::Dismissed => "dismissed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptInteraction {
    pub interaction_id: InteractionId,
    pub interaction_kind: InteractionKind,
    pub tool_call_id: Option<String>,
    pub state: InteractionState,
    pub request: Option<Value>,
    pub response: Option<Value>,
}