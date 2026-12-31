//! Port of `packages/app-core/src/conversation/types.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/app-core/src/conversation/types.ts";
pub const TS_LINES: usize = 336;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ConversationError", "interface"),
    ("ConversationUsage", "interface"),
    ("ConversationStep", "interface"),
    ("ConversationRetry", "interface"),
    ("ConversationRequestTiming", "interface"),
    ("ConversationRequestDebug", "interface"),
    ("ConversationAttachment", "interface"),
    ("ConversationSkill", "interface"),
    ("UserMessageItem", "interface"),
    ("AssistantMessageItem", "interface"),
    ("ReasoningItem", "interface"),
    ("ConversationMedia", "interface"),
    ("ToolProgress", "interface"),
    ("AgentRef", "interface"),
    ("PlanReviewDisplay", "interface"),
    ("ToolCallItem", "interface"),
    ("NotificationItem", "interface"),
    ("CompactionItem", "interface"),
    ("ForkBoundaryItem", "interface"),
    ("ModelContextSource", "type"),
    ("ModelContextTool", "interface"),
    ("ModelContextItem", "interface"),
    ("ModelContextSnapshot", "interface"),
    ("ConversationTurnHeader", "interface"),
    ("ConversationTurn", "interface"),
    ("ConversationTurnsPage", "interface"),
    ("ConversationNotice", "interface"),
    ("ConversationLoadError", "interface"),
    ("ConversationItemStatus", "type"),
    ("ConversationOutcome", "type"),
    ("ConversationEndReason", "type"),
    ("ConversationContinuation", "type"),
    ("ConversationOrigin", "type"),
    ("SystemItem", "type"),
    ("ConversationItem", "type"),
    ("ItemDeltaField", "type"),
    ("ConversationEventFrame", "type"),
    ("ConversationFrame", "type"),
    ("CONVERSATION_FRAME_TYPES", "const"),
];

pub const CONVERSATION_ITEM_STATUS_VALUES: &[&str] = &["running", "ended"];
pub const CONVERSATION_OUTCOME_VALUES: &[&str] = &["completed", "interrupted", "failed"];
pub const CONVERSATION_END_REASON_VALUES: &[&str] = &[
    "user_cancelled",
    "aborted",
    "max_steps",
    "error",
    "filtered",
    "blocked",
];
pub const CONVERSATION_CONTINUATION_VALUES: &[&str] = &["turn", "background", "none"];
pub const ITEM_DELTA_FIELD_VALUES: &[&str] = &["text", "input_text", "output"];
pub const MODEL_CONTEXT_SOURCE_VALUES: &[&str] = &[
    "reminder",
    "skill",
    "hook",
    "trigger",
    "tool_schema",
];
pub const CONVERSATION_FRAME_TYPES: &[&str] = &[
    "turns",
    "turns.removed",
    "turns.failed",
    "turn.started",
    "turn.updated",
    "turn.ended",
    "item.started",
    "item.updated",
    "item.ended",
    "item.delta",
    "item.removed",
    "model_context.snapshot",
    "notice",
];

pub fn is_conversation_frame_type(value: &str) -> bool {
    CONVERSATION_FRAME_TYPES.contains(&value)
}

pub type ConversationItemStatus = String;
pub type ConversationOutcome = String;
pub type ConversationEndReason = String;
pub type ConversationContinuation = String;
pub type ItemDeltaField = String;
pub type ModelContextSource = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationError {
    pub code: String,
    pub message: String,
    pub name: Option<String>,
    pub status_code: Option<f64>,
    pub request_id: Option<String>,
    pub retryable: Option<bool>,
    pub provider_error_code: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationUsage {
    pub input_other: f64,
    pub output: f64,
    pub input_cache_read: f64,
    pub input_cache_creation: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationRequestTiming {
    pub first_token_ms: Option<f64>,
    pub stream_ms: Option<f64>,
    pub request_build_ms: Option<f64>,
    pub server_first_token_ms: Option<f64>,
    pub server_decode_ms: Option<f64>,
    pub client_consume_ms: Option<f64>,
    pub client_blocked_ms: Option<f64>,
    pub first_token_offset_ms: Option<f64>,
    pub last_token_offset_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationStep {
    pub index: f64,
    pub outcome: ConversationOutcome,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub finish_reason: Option<String>,
    pub usage: Option<ConversationUsage>,
    pub timing: Option<ConversationRequestTiming>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationRetryError {
    pub name: String,
    pub message: String,
    pub status_code: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationRetry {
    pub attempt: f64,
    pub next_attempt: f64,
    pub max_attempts: f64,
    pub delay_ms: f64,
    pub error: ConversationRetryError,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationRequestDebug {
    pub finish_reason: Option<String>,
    pub usage: Option<ConversationUsage>,
    pub timing: Option<ConversationRequestTiming>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationItemBase {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversationOrigin {
    User,
    Skill {
        name: String,
        path: Option<String>,
        args: Option<String>,
    },
    PluginCommand {
        plugin_id: String,
        command: String,
        args: Option<String>,
    },
    Cron {
        job_id: String,
        schedule: String,
        recurring: bool,
        coalesced_count: f64,
        stale: bool,
    },
    Hook {
        hook_event: String,
    },
    Goal,
    Retry,
    System,
}

impl Default for ConversationOrigin {
    fn default() -> Self {
        Self::User
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationAttachment {
    pub kind: String,
    pub file_id: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<f64>,
    pub ordinal: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationSkill {
    pub name: String,
    pub path: Option<String>,
    pub args: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserMessageItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub prompt_ids: Vec<String>,
    pub placement: String,
    pub origin: ConversationOrigin,
    pub text: String,
    pub attachments: Vec<ConversationAttachment>,
    pub skills: Vec<ConversationSkill>,
    pub metadata: Option<HashMap<String, Value>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssistantMessageItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReasoningItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub text: String,
    pub started_at: String,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationMedia {
    pub kind: String,
    pub file_id: Option<String>,
    pub url: Option<String>,
    pub media_type: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolProgress {
    pub percent: Option<f64>,
    pub status: Option<String>,
    pub custom_kind: Option<String>,
    pub custom_data: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentRef {
    pub agent_id: String,
    pub role: String,
    pub swarm_index: Option<f64>,
    pub task_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanReviewOption {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanReviewReview {
    pub state: String,
    pub selected_option: Option<String>,
    pub feedback: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanReviewDisplay {
    pub kind: String,
    pub plan: String,
    pub path: Option<String>,
    pub options: Vec<PlanReviewOption>,
    pub review: PlanReviewReview,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCallItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub name: String,
    pub stage: Option<String>,
    pub input: Option<Value>,
    pub input_text: Option<String>,
    pub display: Option<Value>,
    pub fields: Option<HashMap<String, Value>>,
    pub output: Option<String>,
    pub media: Option<Vec<ConversationMedia>>,
    pub error: Option<String>,
    pub note: Option<String>,
    pub progress: Option<ToolProgress>,
    pub task_id: Option<String>,
    pub interaction_id: Option<String>,
    pub agent_refs: Option<Vec<AgentRef>>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotificationSource {
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotificationOutput {
    pub file: Option<String>,
    pub preview: Option<String>,
    pub bytes: Option<f64>,
    pub truncated: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NotificationAnswerValue {
    Text(String),
    True,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotificationAnswer {
    pub answers: HashMap<String, NotificationAnswerValue>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotificationItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub notification_id: String,
    pub title: String,
    pub body: String,
    pub severity: String,
    pub notification_type: String,
    pub source: NotificationSource,
    pub task_id: Option<String>,
    pub agent_id: Option<String>,
    pub output: Option<NotificationOutput>,
    pub answer: Option<NotificationAnswer>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompactionItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub kind: String,
    pub trigger: String,
    pub instruction: Option<String>,
    pub tokens_before: Option<f64>,
    pub tokens_after: Option<f64>,
    pub compacted_count: Option<f64>,
    pub summary: Option<String>,
    pub error: Option<ConversationError>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForkedFrom {
    pub agent_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForkBoundaryItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub kind: String,
    pub source: String,
    pub forked_from: ForkedFrom,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SystemItem {
    Compaction(CompactionItem),
    ForkBoundary(ForkBoundaryItem),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelContextTool {
    pub name: String,
    pub description: String,
    pub parameters: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelContextItem {
    pub item_id: String,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: String,
    pub r#type: String,
    pub source: ModelContextSource,
    pub name: Option<String>,
    pub path: Option<String>,
    pub text: String,
    pub tools: Option<Vec<ModelContextTool>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelContextSnapshot {
    pub system_prompt: Option<String>,
    pub tools: Option<Vec<ModelContextTool>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversationItem {
    UserMessage(UserMessageItem),
    AssistantMessage(AssistantMessageItem),
    Reasoning(ReasoningItem),
    ToolCall(ToolCallItem),
    Notification(NotificationItem),
    System(SystemItem),
    ModelContext(ModelContextItem),
}

impl ConversationItem {
    pub fn item_type(&self) -> &'static str {
        match self {
            Self::UserMessage(_) => "user_message",
            Self::AssistantMessage(_) => "assistant_message",
            Self::Reasoning(_) => "reasoning",
            Self::ToolCall(_) => "tool_call",
            Self::Notification(_) => "notification",
            Self::System(_) => "system",
            Self::ModelContext(_) => "model_context",
        }
    }

    pub fn item_id(&self) -> &str {
        match self {
            Self::UserMessage(item) => &item.item_id,
            Self::AssistantMessage(item) => &item.item_id,
            Self::Reasoning(item) => &item.item_id,
            Self::ToolCall(item) => &item.item_id,
            Self::Notification(item) => &item.item_id,
            Self::System(SystemItem::Compaction(item)) => &item.item_id,
            Self::System(SystemItem::ForkBoundary(item)) => &item.item_id,
            Self::ModelContext(item) => &item.item_id,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationTurnHeader {
    pub turn_id: String,
    pub ordinal: f64,
    pub kind: String,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub end_reason: Option<ConversationEndReason>,
    pub continuation: Option<ConversationContinuation>,
    pub error: Option<ConversationError>,
    pub retry: Option<ConversationRetry>,
    pub turn_number: Option<f64>,
    pub prompt_ids: Option<Vec<String>>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_ms: Option<f64>,
    pub usage: Option<ConversationUsage>,
    pub steps: Vec<ConversationStep>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationTurn {
    pub turn_id: String,
    pub ordinal: f64,
    pub kind: String,
    pub status: ConversationItemStatus,
    pub outcome: Option<ConversationOutcome>,
    pub end_reason: Option<ConversationEndReason>,
    pub continuation: Option<ConversationContinuation>,
    pub error: Option<ConversationError>,
    pub retry: Option<ConversationRetry>,
    pub turn_number: Option<f64>,
    pub prompt_ids: Option<Vec<String>>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_ms: Option<f64>,
    pub usage: Option<ConversationUsage>,
    pub steps: Vec<ConversationStep>,
    pub items: Vec<ConversationItem>,
}

impl ConversationTurn {
    pub fn header(&self) -> ConversationTurnHeader {
        ConversationTurnHeader {
            turn_id: self.turn_id.clone(),
            ordinal: self.ordinal,
            kind: self.kind.clone(),
            status: self.status.clone(),
            outcome: self.outcome.clone(),
            end_reason: self.end_reason.clone(),
            continuation: self.continuation.clone(),
            error: self.error.clone(),
            retry: self.retry.clone(),
            turn_number: self.turn_number,
            prompt_ids: self.prompt_ids.clone(),
            started_at: self.started_at.clone(),
            ended_at: self.ended_at.clone(),
            duration_ms: self.duration_ms,
            usage: self.usage.clone(),
            steps: self.steps.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationTurnsPage {
    pub turns: Vec<ConversationTurn>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCallItemPatch {
    pub item_id: Option<String>,
    pub step_index: Option<f64>,
    pub debug: Option<ConversationRequestDebug>,
    pub status: Option<ConversationItemStatus>,
    pub outcome: Option<ConversationOutcome>,
    pub created_at: Option<String>,
    pub r#type: Option<String>,
    pub name: Option<String>,
    pub stage: Option<String>,
    pub input: Option<Value>,
    pub input_text: Option<String>,
    pub display: Option<Value>,
    pub fields: Option<HashMap<String, Value>>,
    pub output: Option<String>,
    pub media: Option<Vec<ConversationMedia>>,
    pub error: Option<String>,
    pub note: Option<String>,
    pub progress: Option<ToolProgress>,
    pub task_id: Option<String>,
    pub interaction_id: Option<String>,
    pub agent_refs: Option<Vec<AgentRef>>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversationEventFrame {
    TurnStarted {
        turn: ConversationTurnHeader,
    },
    TurnUpdated {
        turn_id: String,
        step: Option<ConversationStep>,
        retry: Option<ConversationRetry>,
    },
    TurnEnded {
        turn: ConversationTurnHeader,
    },
    ItemStarted {
        turn_id: String,
        item: ConversationItem,
    },
    ItemUpdated {
        turn_id: String,
        item_id: String,
        set: ToolCallItemPatch,
    },
    ItemDelta {
        turn_id: String,
        item_id: String,
        field: ItemDeltaField,
        delta: String,
    },
    ItemEnded {
        turn_id: String,
        item: ConversationItem,
    },
    ItemRemoved {
        turn_id: String,
        item_id: String,
    },
    TurnsRemoved {
        turn_ids: Vec<String>,
    },
    ModelContextSnapshot {
        system_prompt: Option<String>,
        tools: Option<Vec<ModelContextTool>>,
    },
}

impl ConversationEventFrame {
    pub fn frame_type(&self) -> &'static str {
        match self {
            Self::TurnStarted { .. } => "turn.started",
            Self::TurnUpdated { .. } => "turn.updated",
            Self::TurnEnded { .. } => "turn.ended",
            Self::ItemStarted { .. } => "item.started",
            Self::ItemUpdated { .. } => "item.updated",
            Self::ItemDelta { .. } => "item.delta",
            Self::ItemEnded { .. } => "item.ended",
            Self::ItemRemoved { .. } => "item.removed",
            Self::TurnsRemoved { .. } => "turns.removed",
            Self::ModelContextSnapshot { .. } => "model_context.snapshot",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationNotice {
    pub level: String,
    pub title: String,
    pub detail: Option<String>,
    pub code: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationLoadError {
    pub code: f64,
    pub msg: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversationFrame {
    Turns(ConversationTurnsPage),
    TurnsFailed(ConversationLoadError),
    Event(ConversationEventFrame),
    Notice(ConversationNotice),
}

impl ConversationFrame {
    pub fn frame_type(&self) -> &'static str {
        match self {
            Self::Turns(_) => "turns",
            Self::TurnsFailed(_) => "turns.failed",
            Self::Event(event) => event.frame_type(),
            Self::Notice(_) => "notice",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn frame_type_set_matches_all_variants() {
        assert_eq!(CONVERSATION_FRAME_TYPES.len(), 13);
        for value in [
            "turns",
            "turns.removed",
            "turns.failed",
            "turn.started",
            "turn.updated",
            "turn.ended",
            "item.started",
            "item.updated",
            "item.ended",
            "item.delta",
            "item.removed",
            "model_context.snapshot",
            "notice",
        ] {
            assert!(is_conversation_frame_type(value));
        }
        assert!(!is_conversation_frame_type("turn.unknown"));
    }

    #[core::prelude::v1::test]
    fn model_context_item_and_snapshot_match_ts() {
        let tool = ModelContextTool {
            name: "read".into(),
            description: "Read a file".into(),
            parameters: HashMap::new(),
        };
        let item = ConversationItem::ModelContext(ModelContextItem {
            item_id: "mc1".into(),
            r#type: "model_context".into(),
            source: "tool_schema".into(),
            text: "added tool".into(),
            tools: Some(vec![tool.clone()]),
            ..Default::default()
        });
        assert_eq!(item.item_type(), "model_context");
        assert_eq!(item.item_id(), "mc1");
        let frame = ConversationEventFrame::ModelContextSnapshot {
            system_prompt: Some("You are Kimi".into()),
            tools: Some(vec![tool]),
        };
        assert_eq!(frame.frame_type(), "model_context.snapshot");
    }

    #[core::prelude::v1::test]
    fn turn_header_is_preserved_on_turns_and_events() {
        let header = ConversationTurnHeader {
            turn_id: "t1".into(),
            ordinal: 1.0,
            kind: "agent".into(),
            status: "running".into(),
            outcome: Some("completed".into()),
            prompt_ids: Some(vec!["p1".into()]),
            steps: vec![ConversationStep {
                index: 0.0,
                outcome: "completed".into(),
                started_at: "now".into(),
                usage: Some(ConversationUsage {
                    input_other: 1.0,
                    output: 2.0,
                    input_cache_read: 3.0,
                    input_cache_creation: 4.0,
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let turn = ConversationTurn {
            turn_id: header.turn_id.clone(),
            ordinal: header.ordinal,
            kind: header.kind.clone(),
            status: header.status.clone(),
            outcome: header.outcome.clone(),
            prompt_ids: header.prompt_ids.clone(),
            steps: header.steps.clone(),
            items: vec![ConversationItem::AssistantMessage(AssistantMessageItem {
                item_id: "i1".into(),
                r#type: "assistant_message".into(),
                text: "hi".into(),
                ..Default::default()
            })],
            ..Default::default()
        };
        assert_eq!(turn.header(), header);
        assert_eq!(turn.items[0].item_type(), "assistant_message");
        assert_eq!(turn.items[0].item_id(), "i1");
        let frame = ConversationFrame::Event(ConversationEventFrame::TurnStarted {
            turn: header,
        });
        assert_eq!(frame.frame_type(), "turn.started");
        let notice = ConversationFrame::Notice(ConversationNotice {
            level: "warning".into(),
            title: "t".into(),
            detail: Some("d".into()),
            code: None,
        });
        assert_eq!(notice.frame_type(), "notice");
    }

    #[core::prelude::v1::test]
    fn keeps_optional_fields_absent_instead_of_zero_or_empty() {
        let item = ToolCallItem::default();
        assert_eq!(item.input, None);
        assert_eq!(item.started_at, "");
        let event = ConversationEventFrame::ItemUpdated {
            turn_id: "t1".into(),
            item_id: "i1".into(),
            set: ToolCallItemPatch {
                output: Some("done".into()),
                ..Default::default()
            },
        };
        assert_eq!(event.frame_type(), "item.updated");
    }
}
