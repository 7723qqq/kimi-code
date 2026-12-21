//! Port of `packages/transcript/src/contract/projections.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

use crate::packages::transcript::src::model::frame::{AgentRef, AgentRefRole};
use crate::packages::transcript::src::model::interaction::{InteractionKind, InteractionState};
use crate::packages::transcript::src::model::task::{TaskKind, TaskState, TranscriptTask};
use crate::packages::transcript::src::model::turn::{StepUsage, TurnState};

pub const TS_SOURCE: &str = "packages/transcript/src/contract/projections.ts";
pub const TS_LINES: usize = 132;

pub const TS_FUNCTIONS: &[&str] = &[
    "mapTurnEndState",
    "mapTurnEndState",
    "mapTurnEndState",
    "mapTaskKind",
    "mapInteractionEndState",
    "subagentRunTaskState",
    "applySubagentRunToTask",
    "buildSubagentSpawnTask",
    "subagentAgentRef",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SubagentRunPatch", "interface"),
    ("SubagentSpawnFields", "interface"),
    ("SubagentRunEventType", "type"),
    ("mapTurnEndState", "function"),
    ("mapTaskKind", "function"),
    ("mapInteractionEndState", "function"),
    ("subagentRunTaskState", "function"),
    ("applySubagentRunToTask", "function"),
    ("buildSubagentSpawnTask", "function"),
    ("subagentAgentRef", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubagentRunPatch {
    pub result_summary: Option<String>,
    pub usage: Option<StepUsage>,
    pub error: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubagentSpawnFields {
    pub subagent_id: String,
    pub description: Option<String>,
    pub run_in_background: bool,
    pub model: Option<String>,
    pub thinking_effort: Option<String>,
}

pub type SubagentRunEventType = str;

pub fn map_turn_end_state(reason: &str) -> Option<TurnState> {
    match reason {
        "completed" => Some(TurnState::Completed),
        "cancelled" => Some(TurnState::Cancelled),
        "failed" | "blocked" => Some(TurnState::Failed),
        _ => None,
    }
}

pub fn map_task_kind(kind: Option<&str>) -> TaskKind {
    match kind {
        Some("process") => TaskKind::Shell,
        Some("agent") => TaskKind::Subagent,
        _ => TaskKind::Other,
    }
}

fn is_engine_cancellation(response: &Value) -> bool {
    let Some(object) = response.as_object() else { return false; };
    if object.get("cancelled") != Some(&Value::Bool(true)) {
        return false;
    }
    matches!(
        object.get("reason").and_then(Value::as_str),
        Some("turn_ended") | Some("agent_closed") | Some("unsupported")
    )
}

pub fn map_interaction_end_state(kind: InteractionKind, response: &Value) -> InteractionState {
    if is_engine_cancellation(response) {
        return InteractionState::Cancelled;
    }
    if kind == InteractionKind::Question {
        return if response.is_null() { InteractionState::Dismissed } else { InteractionState::Answered };
    }
    let decision = response.get("decision").and_then(Value::as_str);
    match decision {
        Some("approved") => InteractionState::Approved,
        Some("rejected") => InteractionState::Rejected,
        Some("cancelled") => InteractionState::Cancelled,
        _ => InteractionState::Cancelled,
    }
}

pub fn subagent_run_task_state(event_type: &str) -> TaskState {
    match event_type {
        "subagent.completed" => TaskState::Completed,
        "subagent.failed" => TaskState::Failed,
        "subagent.cancelled" => TaskState::Killed,
        "subagent.started" | "subagent.suspended" => TaskState::Running,
        _ => TaskState::Running,
    }
}

pub fn apply_subagent_run_to_task(
    prev: &TranscriptTask,
    event_type: &str,
    patch: &SubagentRunPatch,
    at: Option<&str>,
) -> TranscriptTask {
    let state = subagent_run_task_state(event_type);
    let mut next = prev.clone();
    next.state = state;
    next.ended_at = if state == TaskState::Running {
        None
    } else {
        at.map(str::to_string)
    };
    next.result_summary = patch.result_summary.clone().or_else(|| prev.result_summary.clone());
    next.usage = patch.usage.clone().or_else(|| prev.usage.clone());
    next.error = patch.error.clone().or_else(|| prev.error.clone());
    next.state_reason = patch.reason.clone().or_else(|| prev.state_reason.clone());
    next
}

pub fn build_subagent_spawn_task(
    task_id: &str,
    fields: &SubagentSpawnFields,
    at: Option<&str>,
) -> TranscriptTask {
    TranscriptTask {
        task_id: task_id.to_string(),
        kind: TaskKind::Subagent,
        state: TaskState::Running,
        detached: fields.run_in_background,
        description: fields.description.clone(),
        agent_id: Some(fields.subagent_id.clone()),
        output_tail: String::new(),
        started_at: at.map(str::to_string),
        ended_at: None,
        result_summary: None,
        error: None,
        state_reason: None,
        usage: None,
        model: fields.model.clone(),
        thinking_effort: fields.thinking_effort.clone(),
    }
}

pub fn subagent_agent_ref(subagent_id: &str, swarm_index: Option<f64>) -> AgentRef {
    AgentRef {
        agent_id: subagent_id.to_string(),
        role: Some(if swarm_index.is_none() { AgentRefRole::Child } else { AgentRefRole::Member }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::transcript::src::model::task::{TaskKind, TaskState};
    use serde_json::json;

    #[test]
    fn maps_end_states_and_kinds() {
        assert_eq!(map_turn_end_state("completed"), Some(TurnState::Completed));
        assert_eq!(map_turn_end_state("cancelled"), Some(TurnState::Cancelled));
        assert_eq!(map_turn_end_state("failed"), Some(TurnState::Failed));
        assert_eq!(map_turn_end_state("blocked"), Some(TurnState::Failed));
        assert_eq!(map_turn_end_state("other"), None);
        assert_eq!(map_task_kind(Some("process")), TaskKind::Shell);
        assert_eq!(map_task_kind(Some("agent")), TaskKind::Subagent);
        assert_eq!(map_task_kind(Some("x")), TaskKind::Other);
        assert_eq!(map_task_kind(None), TaskKind::Other);
    }

    #[test]
    fn maps_interaction_outcomes() {
        assert_eq!(
            map_interaction_end_state(InteractionKind::Approval, &json!({ "decision": "approved" })),
            InteractionState::Approved
        );
        assert_eq!(
            map_interaction_end_state(InteractionKind::Approval, &json!({ "decision": "rejected" })),
            InteractionState::Rejected
        );
        assert_eq!(
            map_interaction_end_state(InteractionKind::Approval, &json!({ "decision": "cancelled" })),
            InteractionState::Cancelled
        );
        assert_eq!(
            map_interaction_end_state(InteractionKind::Approval, &json!({ "decision": "weird" })),
            InteractionState::Cancelled
        );
        assert_eq!(map_interaction_end_state(InteractionKind::Question, &Value::Null), InteractionState::Dismissed);
        assert_eq!(map_interaction_end_state(InteractionKind::Question, &json!({ "answer": "a" })), InteractionState::Answered);
        assert_eq!(
            map_interaction_end_state(
                InteractionKind::Question,
                &json!({ "cancelled": true, "reason": "turn_ended" })
            ),
            InteractionState::Cancelled
        );
        assert_eq!(
            map_interaction_end_state(
                InteractionKind::Question,
                &json!({ "cancelled": true, "reason": "user" })
            ),
            InteractionState::Answered
        );
        assert_eq!(
            map_interaction_end_state(InteractionKind::Approval, &json!({ "cancelled": true, "reason": "agent_closed" })),
            InteractionState::Cancelled
        );
    }

    #[test]
    fn applies_subagent_run_updates_and_builds_spawn_task() {
        assert_eq!(subagent_run_task_state("subagent.completed"), TaskState::Completed);
        assert_eq!(subagent_run_task_state("subagent.failed"), TaskState::Failed);
        assert_eq!(subagent_run_task_state("subagent.cancelled"), TaskState::Killed);
        assert_eq!(subagent_run_task_state("subagent.started"), TaskState::Running);
        assert_eq!(subagent_run_task_state("subagent.suspended"), TaskState::Running);

        let fields = SubagentSpawnFields {
            subagent_id: "sub1".into(),
            description: Some("desc".into()),
            run_in_background: true,
            model: Some("m".into()),
            thinking_effort: None,
        };
        let task = build_subagent_spawn_task("t1", &fields, Some("2025-01-01T00:00:00Z"));
        assert_eq!(task.task_id, "t1");
        assert_eq!(task.kind, TaskKind::Subagent);
        assert_eq!(task.state, TaskState::Running);
        assert!(task.detached);
        assert_eq!(task.description.as_deref(), Some("desc"));
        assert_eq!(task.agent_id.as_deref(), Some("sub1"));
        assert_eq!(task.output_tail, "");
        assert_eq!(task.started_at.as_deref(), Some("2025-01-01T00:00:00Z"));
        assert_eq!(task.ended_at, None);
        assert_eq!(task.model.as_deref(), Some("m"));
        assert_eq!(task.thinking_effort, None);

        let usage = StepUsage { input_other: 1.0, output: 2.0, input_cache_read: 3.0, input_cache_creation: 4.0 };
        let patch = SubagentRunPatch {
            result_summary: Some("done".into()),
            usage: Some(usage.clone()),
            error: Some("bad".into()),
            reason: Some("r".into()),
        };
        let done = apply_subagent_run_to_task(&task, "subagent.completed", &patch, Some("2025-01-02T00:00:00Z"));
        assert_eq!(done.state, TaskState::Completed);
        assert_eq!(done.ended_at.as_deref(), Some("2025-01-02T00:00:00Z"));
        assert_eq!(done.result_summary.as_deref(), Some("done"));
        assert_eq!(done.usage, Some(usage));
        assert_eq!(done.error.as_deref(), Some("bad"));
        assert_eq!(done.state_reason.as_deref(), Some("r"));

        let empty = SubagentRunPatch::default();
        let running = apply_subagent_run_to_task(&done, "subagent.started", &empty, Some("2025-01-03T00:00:00Z"));
        assert_eq!(running.state, TaskState::Running);
        assert_eq!(running.ended_at, None);
        assert_eq!(running.result_summary.as_deref(), Some("done"));
        assert_eq!(running.error.as_deref(), Some("bad"));
        assert_eq!(running.state_reason.as_deref(), Some("r"));
    }

    #[test]
    fn builds_agent_refs() {
        let child = subagent_agent_ref("sub1", None);
        assert_eq!(child.agent_id, "sub1");
        assert_eq!(child.role, Some(AgentRefRole::Child));
        let member = subagent_agent_ref("sub1", Some(0.0));
        assert_eq!(member.role, Some(AgentRefRole::Member));
    }
}
