//! Port of `packages/transcript/src/history/foldFacts.ts` (830 lines).
//!
//! Full port of the wire-record facts fold: tasks, interactions, markers,
//! turn/id realignment, undo anchors and subagent refs. Records stay
//! `serde_json::Value` (the TS `HistoryWireRecord` is an open object), and the
//! projector exposes the same `syncBase` / `add` / `result` surface, also
//! implementing the `WireFactsProjector` seam from `projector/wireProjector.rs`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::borrow::Borrow;

use serde_json::Map;

use crate::packages::transcript::src::contract::origin::{
    is_undo_anchor_turn_origin, is_visible_turn_origin, map_turn_origin,
};
use crate::packages::transcript::src::contract::projections::{
    apply_subagent_run_to_task, build_subagent_spawn_task, map_interaction_end_state, map_task_kind,
    map_turn_end_state, subagent_agent_ref, SubagentRunPatch, SubagentSpawnFields,
};
use crate::packages::transcript::src::model::frame::{AgentRef, TranscriptFrame};
use crate::packages::transcript::src::model::ids::{step_id, turn_id as export_turn_key};
use crate::packages::transcript::src::model::interaction::{
    InteractionKind, InteractionState, TranscriptInteraction,
};
use crate::packages::transcript::src::model::item::{
    TranscriptItem, TranscriptMarker, TranscriptTaskRef,
};
use crate::packages::transcript::src::model::task::{TaskKind, TaskState, TranscriptTask};
use crate::packages::transcript::src::model::turn::{
    StepState, StepUsage, TranscriptStep, TranscriptTurn, TurnOrigin, TurnState,
};
use crate::packages::transcript::src::ops::operation::AgentTranscriptSnapshot;
use crate::packages::transcript::src::projector::wireProjector::{WireFactsProjector, WireRecord};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/transcript/src/history/foldFacts.ts";
pub const TS_LINES: usize = 830;

pub const TS_FUNCTIONS: &[&str] = &["foldWireRecordFacts", "createWireRecordFactsProjector"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HistoryWireRecord", "interface"),
    ("WireRecordFactsProjector", "interface"),
    ("WireRecordFactsProjectionOptions", "interface"),
    ("foldWireRecordFacts", "function"),
    ("createWireRecordFactsProjector", "function"),
];

/// `TASK_STATES` in the TS source.
pub const TASK_STATES: &[&str] = &[
    "running",
    "completed",
    "failed",
    "timed_out",
    "killed",
    "lost",
];

/// `HistoryWireRecord` is an open object (`{ type: string; time?: number; [key: string]: unknown }`).
pub type HistoryWireRecord = Value;

pub type ResolvePlanRevisionKey = dyn Fn(&str) -> String;

/// `WireRecordFactsProjectionOptions`; every field is optional in TS.
#[derive(Clone, Default)]
pub struct WireRecordFactsProjectionOptions {
    pub agentId: Option<String>,
    pub resolvePlanRevisionKey: Option<Arc<ResolvePlanRevisionKey>>,
    pub activeWireTurnId: Option<f64>,
}

/// Wire payload shapes cast by the TS source. Every field the TS interface
/// declares as `unknown` stays `Option<Value>` (`None` when the property is
/// absent), so the `typeof` checks in the fold stay explicit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskInfoPayload {
    pub taskId: Option<Value>,
    pub kind: Option<Value>,
    pub status: Option<Value>,
    pub detached: Option<Value>,
    pub description: Option<Value>,
    pub agentId: Option<Value>,
    pub startedAt: Option<Value>,
    pub endedAt: Option<Value>,
}

impl TaskInfoPayload {
    pub fn from_record(record: &Value) -> Option<Self> {
        let info = record.get("info")?.as_object()?;
        Some(Self {
            taskId: info.get("taskId").cloned(),
            kind: info.get("kind").cloned(),
            status: info.get("status").cloned(),
            detached: info.get("detached").cloned(),
            description: info.get("description").cloned(),
            agentId: info.get("agentId").cloned(),
            startedAt: info.get("startedAt").cloned(),
            endedAt: info.get("endedAt").cloned(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionRequestPayload {
    pub id: Option<Value>,
    pub kind: Option<Value>,
    pub toolCallId: Option<Value>,
    pub request: Option<Value>,
}

impl InteractionRequestPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            id: record.get("id").cloned(),
            kind: record.get("kind").cloned(),
            toolCallId: record.get("toolCallId").cloned(),
            request: record.get("request").cloned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionResolvedPayload {
    pub id: Option<Value>,
    pub response: Option<Value>,
}

impl InteractionResolvedPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            id: record.get("id").cloned(),
            response: record.get("response").cloned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanRevisionPayload {
    pub id: Option<Value>,
    pub version: Option<Value>,
    pub key: Option<Value>,
    pub path: Option<Value>,
    pub sha256: Option<Value>,
    pub bytes: Option<Value>,
}

impl PlanRevisionPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            id: record.get("id").cloned(),
            version: record.get("version").cloned(),
            key: record.get("key").cloned(),
            path: record.get("path").cloned(),
            sha256: record.get("sha256").cloned(),
            bytes: record.get("bytes").cloned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnEndedPayload {
    pub turnId: Option<Value>,
    pub reason: Option<Value>,
    pub error: Option<Value>,
    pub durationMs: Option<Value>,
}

impl TurnEndedPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            turnId: record.get("turnId").cloned(),
            reason: record.get("reason").cloned(),
            error: record.get("error").cloned(),
            durationMs: record.get("durationMs").cloned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnStepInterruptedPayload {
    pub turnId: Option<Value>,
    pub step: Option<Value>,
    pub reason: Option<Value>,
    pub message: Option<Value>,
}

impl TurnStepInterruptedPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            turnId: record.get("turnId").cloned(),
            step: record.get("step").cloned(),
            reason: record.get("reason").cloned(),
            message: record.get("message").cloned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnPromptPayload {
    pub origin: Option<Value>,
    pub promptId: Option<Value>,
    pub turnId: Option<Value>,
}

impl TurnPromptPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            origin: record.get("origin").cloned(),
            promptId: record.get("promptId").cloned(),
            turnId: record.get("turnId").cloned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextUndoPayload {
    pub count: Option<Value>,
}

impl ContextUndoPayload {
    pub fn from_record(record: &Value) -> Self {
        Self { count: record.get("count").cloned() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextAppendMessage {
    pub id: Option<Value>,
    pub role: Option<Value>,
    pub origin: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextAppendMessagePayload {
    pub message: Option<ContextAppendMessage>,
}

impl ContextAppendMessagePayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            message: record.get("message").and_then(Value::as_object).map(|message| {
                ContextAppendMessage {
                    id: message.get("id").cloned(),
                    role: message.get("role").cloned(),
                    origin: message.get("origin").cloned(),
                }
            }),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnCancelPayload {
    pub turnId: Option<Value>,
    pub target: Option<Value>,
    pub reason: Option<Value>,
}

impl TurnCancelPayload {
    pub fn from_record(record: &Value) -> Self {
        Self {
            turnId: record.get("turnId").cloned(),
            target: record.get("target").cloned(),
            reason: record.get("reason").cloned(),
        }
    }
}

/// A JS number used as a `Map`/`Set` key: `SameValueZero` equality
/// (`NaN` equals itself, `+0` equals `-0`).
#[derive(Clone, Copy, Debug)]
pub struct JsNumber(pub f64);

impl PartialEq for JsNumber {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 || (self.0.is_nan() && other.0.is_nan())
    }
}

impl Eq for JsNumber {}

/// Insertion-ordered map mirroring the JS `Map` operations used by the fold.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderedMap<K, V> {
    entries: Vec<(K, V)>,
}

impl<K, V> Default for OrderedMap<K, V> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<K: Eq, V> OrderedMap<K, V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        self.entries
            .iter()
            .find(|(candidate, _)| candidate.borrow() == key)
            .map(|(_, value)| value)
    }

    pub fn get_mut<Q>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        self.entries
            .iter_mut()
            .find(|(candidate, _)| candidate.borrow() == key)
            .map(|(_, value)| value)
    }

    pub fn has<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        self.get(key).is_some()
    }

    /// JS `Map.set`: replaces the value in place, otherwise appends.
    pub fn set(&mut self, key: K, value: V) {
        if let Some((_, existing)) = self.entries.iter_mut().find(|(candidate, _)| *candidate == key)
        {
            *existing = value;
        } else {
            self.entries.push((key, value));
        }
    }

    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let index = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate.borrow() == key)?;
        Some(self.entries.remove(index).1)
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.entries.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(key, value)| (key, value))
    }
}

impl<K: Eq> OrderedMap<K, ()> {
    /// JS `Set.add`.
    pub fn add(&mut self, key: K) {
        self.set(key, ());
    }

    /// JS `Set.delete`; returns whether the key was present.
    pub fn delete<Q>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        self.remove(key).is_some()
    }
}

pub type OrderedSet<K> = OrderedMap<K, ()>;

#[derive(Clone, Debug, PartialEq)]
pub struct UndoAnchor {
    pub firstRawTurnId: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubagentRef {
    pub r#ref: AgentRef,
    pub index: Option<f64>,
}

/// `WireRecordFactsProjector` from the TS source.
pub struct WireRecordFactsProjector {
    options: WireRecordFactsProjectionOptions,
    tasks: OrderedMap<String, TranscriptTask>,
    interactions: OrderedMap<String, TranscriptInteraction>,
    ended_turns: OrderedMap<JsNumber, Value>,
    interrupted_steps: OrderedMap<JsNumber, OrderedMap<JsNumber, Value>>,
    turn_prompt_ids: OrderedMap<JsNumber, String>,
    turn_origins: OrderedMap<JsNumber, Option<Value>>,
    turn_started_times: OrderedMap<JsNumber, String>,
    turn_prompt_times: OrderedMap<JsNumber, String>,
    has_explicit_turn_id: bool,
    next_turn_id: f64,
    cancelled_turn_ids: OrderedSet<JsNumber>,
    hidden_turn_ids: OrderedSet<JsNumber>,
    undo_anchors: Vec<UndoAnchor>,
    pending_undo_anchor_turn_ids: Vec<f64>,
    undo_anchor_floor: usize,
    appended: Vec<TranscriptItem>,
    active_cancel_turn_ids: OrderedSet<JsNumber>,
    marker_seq: f64,
    last_synced_base_items: usize,
    used_ref_ids: OrderedSet<String>,
    subagent_tasks: OrderedMap<String, String>,
    subagent_refs: OrderedMap<String, OrderedMap<String, SubagentRef>>,
}

impl WireRecordFactsProjector {
    pub fn new(options: WireRecordFactsProjectionOptions) -> Self {
        Self {
            options,
            tasks: OrderedMap::default(),
            interactions: OrderedMap::default(),
            ended_turns: OrderedMap::default(),
            interrupted_steps: OrderedMap::default(),
            turn_prompt_ids: OrderedMap::default(),
            turn_origins: OrderedMap::default(),
            turn_started_times: OrderedMap::default(),
            turn_prompt_times: OrderedMap::default(),
            has_explicit_turn_id: false,
            next_turn_id: 0.0,
            cancelled_turn_ids: OrderedSet::default(),
            hidden_turn_ids: OrderedSet::default(),
            undo_anchors: Vec::new(),
            pending_undo_anchor_turn_ids: Vec::new(),
            undo_anchor_floor: 0,
            appended: Vec::new(),
            active_cancel_turn_ids: OrderedSet::default(),
            marker_seq: 0.0,
            last_synced_base_items: 0,
            used_ref_ids: OrderedSet::default(),
            subagent_tasks: OrderedMap::default(),
            subagent_refs: OrderedMap::default(),
        }
    }

    pub fn sync_base(&mut self, base: &AgentTranscriptSnapshot) {
        self.scan_base(base);
    }

    pub fn add(&mut self, record: &HistoryWireRecord) {
        self.apply_record(record);
    }

    pub fn result(&self, base: &AgentTranscriptSnapshot) -> AgentTranscriptSnapshot {
        self.project(base)
    }

    fn scan_base(&mut self, base: &AgentTranscriptSnapshot) {
        if base.items.len() < self.last_synced_base_items {
            self.last_synced_base_items = 0;
        }
        for item in &base.items[self.last_synced_base_items..] {
            match item {
                TranscriptItem::Marker(marker) => {
                    if let Some(sequence) = marker_sequence(&marker.marker_id) {
                        self.marker_seq = js_math_max([self.marker_seq, sequence]);
                    }
                }
                TranscriptItem::TaskRef(task_ref) => {
                    self.used_ref_ids.add(task_ref.ref_id.clone());
                }
                TranscriptItem::Turn(_) => {}
            }
        }
        self.last_synced_base_items = base.items.len();
    }

    fn skip_cancelled_turn_ids(&mut self) {
        while self
            .cancelled_turn_ids
            .delete(&JsNumber(self.next_turn_id))
        {
            self.hidden_turn_ids.add(JsNumber(self.next_turn_id));
            self.next_turn_id += 1.0;
        }
    }

    fn push_marker(&mut self, marker: &str, record: &HistoryWireRecord) {
        self.marker_seq += 1.0;
        self.appended.push(TranscriptItem::Marker(TranscriptMarker {
            kind: "marker",
            marker_id: format!("m{}", self.marker_seq),
            marker: marker.to_string(),
            payload: Some(payload_of(record)),
            at: record_time_iso(record),
        }));
    }

    fn adopt_spawn_placeholder(
        &mut self,
        agent_id: &str,
        task_id: &str,
    ) -> Option<TranscriptTask> {
        self.subagent_tasks
            .set(agent_id.to_string(), task_id.to_string());
        if agent_id == task_id {
            return None;
        }
        let placeholder = self.tasks.get(agent_id).cloned()?;
        if placeholder.kind != TaskKind::Subagent {
            return None;
        }
        self.tasks.remove(agent_id);
        Some(placeholder)
    }

    fn upsert_task(&mut self, record: &HistoryWireRecord) {
        let Some(info) = TaskInfoPayload::from_record(record) else {
            return;
        };
        let Some(task_id) = info.taskId.as_ref().and_then(Value::as_str) else {
            return;
        };
        let task_id = task_id.to_string();
        let kind = info.kind.as_ref();
        let agent_id = info.agentId.as_ref().and_then(Value::as_str);
        let adopted = if record_type(record) == "task.started"
            && kind.and_then(Value::as_str) == Some("agent")
            && agent_id.is_some_and(|value| !value.is_empty())
        {
            self.adopt_spawn_placeholder(agent_id.unwrap_or(""), &task_id)
        } else {
            None
        };
        let prev = self.tasks.get(&task_id).cloned().or(adopted);
        let status = info.status.as_ref().and_then(Value::as_str);
        let state = status
            .and_then(task_state_from_str)
            .or_else(|| prev.as_ref().map(|task| task.state))
            .unwrap_or(TaskState::Running);
        let detached = match &info.detached {
            Some(Value::Bool(value)) => *value,
            _ => prev.as_ref().map(|task| task.detached).unwrap_or(true),
        };
        let description = info
            .description
            .as_ref()
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| prev.as_ref().and_then(|task| task.description.clone()));
        let next_agent_id = info
            .agentId
            .as_ref()
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| prev.as_ref().and_then(|task| task.agent_id.clone()));
        let output_tail = record
            .get("outputTail")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| prev.as_ref().map(|task| task.output_tail.clone()))
            .unwrap_or_default();
        let started_at = prev
            .as_ref()
            .and_then(|task| task.started_at.clone())
            .or_else(|| epoch_ms_to_iso(info.startedAt.as_ref()));
        let ended_at = epoch_ms_to_iso(info.endedAt.as_ref())
            .or_else(|| prev.as_ref().and_then(|task| task.ended_at.clone()));
        let task = TranscriptTask {
            task_id: task_id.clone(),
            kind: map_task_kind(kind.and_then(Value::as_str)),
            state,
            detached,
            description,
            agent_id: next_agent_id,
            output_tail,
            started_at,
            ended_at,
            result_summary: prev.as_ref().and_then(|task| task.result_summary.clone()),
            error: prev.as_ref().and_then(|task| task.error.clone()),
            state_reason: prev.as_ref().and_then(|task| task.state_reason.clone()),
            usage: prev.as_ref().and_then(|task| task.usage.clone()),
            model: prev.as_ref().and_then(|task| task.model.clone()),
            thinking_effort: prev
                .as_ref()
                .and_then(|task| task.thinking_effort.clone()),
        };
        self.tasks.set(task_id.clone(), task);
        if record_type(record) == "task.started" {
            let ref_id = format!("ref-{task_id}");
            if !self.used_ref_ids.has(ref_id.as_str()) {
                self.used_ref_ids.add(ref_id.clone());
                self.appended.push(TranscriptItem::TaskRef(TranscriptTaskRef {
                    kind: "taskref",
                    ref_id,
                    task_id,
                    at: record_time_iso(record),
                }));
            }
        }
    }

    fn terminalise_subagent(
        &mut self,
        key: &str,
        event_type: &str,
        patch: &SubagentRunPatch,
        at: Option<&str>,
    ) {
        let Some(task) = self.tasks.get(key).cloned() else {
            return;
        };
        let next = apply_subagent_run_to_task(&task, event_type, patch, at);
        self.tasks.set(key.to_string(), next);
    }

    fn apply_record(&mut self, record: &HistoryWireRecord) {
        match record_type(record) {
            "subagent.spawned" => {
                let allowed = match (&self.options.agentId, record.get("parentAgentId")) {
                    (None, _) => true,
                    (Some(expected), Some(Value::String(actual))) => expected == actual,
                    (Some(_), _) => false,
                };
                if !allowed {
                    return;
                }
                let Some(agent_id) = record.get("subagentId").and_then(Value::as_str) else {
                    return;
                };
                let Some(tool_call_id) = record.get("parentToolCallId").and_then(Value::as_str)
                else {
                    return;
                };
                let task_id = record
                    .get("taskId")
                    .and_then(Value::as_str)
                    .unwrap_or(agent_id);
                self.subagent_tasks
                    .set(agent_id.to_string(), task_id.to_string());
                let index = number_field(record, "swarmIndex");
                let mut refs = self
                    .subagent_refs
                    .get(tool_call_id)
                    .cloned()
                    .unwrap_or_default();
                refs.set(
                    agent_id.to_string(),
                    SubagentRef {
                        r#ref: subagent_agent_ref(agent_id, index),
                        index,
                    },
                );
                self.subagent_refs.set(tool_call_id.to_string(), refs);
                let fields = SubagentSpawnFields {
                    subagent_id: agent_id.to_string(),
                    description: string_field(record, "description").map(str::to_string),
                    run_in_background: matches!(
                        record.get("runInBackground"),
                        Some(Value::Bool(true))
                    ),
                    model: string_field(record, "model").map(str::to_string),
                    thinking_effort: string_field(record, "thinkingEffort").map(str::to_string),
                };
                let at = record_time_iso(record);
                let task = build_subagent_spawn_task(task_id, &fields, at.as_deref());
                self.tasks.set(task_id.to_string(), task);
            }
            "subagent.started" | "subagent.completed" | "subagent.failed"
            | "subagent.cancelled" => {
                let Some(agent_id) = string_field(record, "subagentId") else {
                    return;
                };
                let task_id = self
                    .subagent_tasks
                    .get(agent_id)
                    .cloned()
                    .unwrap_or_else(|| agent_id.to_string());
                let at = record_time_iso(record);
                let patch = SubagentRunPatch {
                    result_summary: string_field(record, "resultSummary").map(str::to_string),
                    usage: read_step_usage(record.get("usage")),
                    error: string_field(record, "error").map(str::to_string),
                    reason: None,
                };
                let event_type = record_type(record);
                self.terminalise_subagent(&task_id, event_type, &patch, at.as_deref());
                if task_id.as_str() != agent_id {
                    self.terminalise_subagent(agent_id, event_type, &patch, at.as_deref());
                }
            }
            "goal.create" | "goal.update" => self.push_marker("goal", record),
            "plan_mode.enter" => self.push_marker("plan.enter", record),
            "plan_mode.exit" | "plan_mode.cancel" => self.push_marker("plan.exit", record),
            "plan.revision" => {
                let payload = PlanRevisionPayload::from_record(record);
                let path = match payload.key.as_ref().and_then(Value::as_str) {
                    Some(key) => match &self.options.resolvePlanRevisionKey {
                        Some(resolve) => Some(resolve(key)),
                        None => Some(key.to_string()),
                    },
                    None => payload
                        .path
                        .as_ref()
                        .and_then(Value::as_str)
                        .map(str::to_string),
                };
                match path {
                    None => self.push_marker("plan.revision", record),
                    Some(path) => {
                        // `const { key: _key, ...rest } = record;` then `{ ...rest, path }`.
                        let mut rest = match record {
                            Value::Object(map) => map.clone(),
                            _ => Map::new(),
                        };
                        rest.remove("key");
                        rest.insert("path".into(), Value::String(path));
                        self.push_marker("plan.revision", &Value::Object(rest));
                    }
                }
            }
            "swarm_mode.enter" => self.push_marker("swarm.enter", record),
            "swarm_mode.exit" => self.push_marker("swarm.exit", record),
            "hello_world_mode.enter" => self.push_marker("hello-world.enter", record),
            "hello_world_mode.exit" => self.push_marker("hello-world.exit", record),
            "hello_world_run.updated" => {
                if record.get("stage").and_then(Value::as_str).is_none() {
                    return;
                }
                self.push_marker("hello-world.stage", record);
            }
            "task.started" | "task.terminated" => self.upsert_task(record),
            "turn.cancel" => {
                let payload = TurnCancelPayload::from_record(record);
                let target = payload.target.as_ref().and_then(Value::as_str);
                let turn_id = payload.turnId.as_ref().and_then(js_number);
                if target == Some("queued") {
                    if let Some(turn_id) = turn_id {
                        if turn_id >= self.next_turn_id {
                            self.cancelled_turn_ids.add(JsNumber(turn_id));
                            self.skip_cancelled_turn_ids();
                            return;
                        }
                    }
                }
                if target != Some("active") {
                    return;
                }
                let Some(turn_id) = turn_id else {
                    return;
                };
                if !is_integer(turn_id)
                    || turn_id < 0.0
                    || self.active_cancel_turn_ids.has(&JsNumber(turn_id))
                {
                    return;
                }
                self.active_cancel_turn_ids.add(JsNumber(turn_id));
                if payload.reason.as_ref().and_then(Value::as_str) != Some("user_cancelled") {
                    return;
                }
                self.push_marker("interruption", record);
            }
            "context.undo" => {
                let payload = ContextUndoPayload::from_record(record);
                let Some(count) = payload.count.as_ref().and_then(js_number) else {
                    return;
                };
                if !is_safe_integer(count) || count <= 0.0 {
                    return;
                }
                let mut first_undone_turn_id: Option<f64> = None;
                let mut i = 0.0;
                while i < count && self.undo_anchors.len() > self.undo_anchor_floor {
                    if let Some(anchor) = self.undo_anchors.pop() {
                        first_undone_turn_id = Some(anchor.firstRawTurnId);
                    }
                    i += 1.0;
                }
                if let Some(first) = first_undone_turn_id {
                    let mut turn_id = first;
                    while turn_id < self.next_turn_id {
                        self.hidden_turn_ids.add(JsNumber(turn_id));
                        let incremented = turn_id + 1.0;
                        // Past 2^53 `turnId++` no longer changes the value; stop
                        // instead of looping forever.
                        if incremented == turn_id {
                            break;
                        }
                        turn_id = incremented;
                    }
                }
            }
            "context.clear" | "context.apply_compaction" => {
                self.undo_anchor_floor = self.undo_anchors.len();
            }
            "context.append_message" => {
                let payload = ContextAppendMessagePayload::from_record(record);
                let Some(message) = payload.message.as_ref() else {
                    return;
                };
                if message.role.as_ref().and_then(Value::as_str) != Some("user") {
                    return;
                }
                let origin = message.origin.as_ref();
                if !is_undo_anchor_turn_origin(origin) {
                    return;
                }
                let message_id = message.id.as_ref().and_then(Value::as_str);
                let matching_index = match message_id {
                    Some(id) => self.pending_undo_anchor_turn_ids.iter().position(|turn_id| {
                        self.turn_prompt_ids
                            .get(&JsNumber(*turn_id))
                            .is_some_and(|prompt_id| prompt_id.as_str() == id)
                    }),
                    None => None,
                };
                let legacy_index = if matching_index.is_none() && message_id.is_some() {
                    self.pending_undo_anchor_turn_ids
                        .iter()
                        .position(|turn_id| !self.turn_prompt_ids.has(&JsNumber(*turn_id)))
                } else {
                    None
                };
                let matched_turn_id = if let Some(index) = matching_index {
                    Some(self.pending_undo_anchor_turn_ids.remove(index))
                } else if let Some(index) = legacy_index {
                    Some(self.pending_undo_anchor_turn_ids.remove(index))
                } else if message_id.is_none() && !self.pending_undo_anchor_turn_ids.is_empty() {
                    Some(self.pending_undo_anchor_turn_ids.remove(0))
                } else {
                    None
                };
                if let (Some(matched), Some(id)) = (matched_turn_id, message_id) {
                    if !self.turn_prompt_ids.has(&JsNumber(matched)) {
                        self.turn_prompt_ids.set(JsNumber(matched), id.to_string());
                    }
                }
                self.undo_anchors.push(UndoAnchor {
                    firstRawTurnId: matched_turn_id.unwrap_or(self.next_turn_id),
                });
            }
            "interaction.request" => {
                let payload = InteractionRequestPayload::from_record(record);
                let interaction_kind = match payload.kind.as_ref().and_then(Value::as_str) {
                    Some("approval") => InteractionKind::Approval,
                    Some("question") => InteractionKind::Question,
                    _ => return,
                };
                let Some(id) = payload.id.as_ref().and_then(Value::as_str) else {
                    return;
                };
                let request = payload.request.as_ref();
                let tool_call_id = payload
                    .toolCallId
                    .as_ref()
                    .and_then(Value::as_str)
                    .or_else(|| request.and_then(|value| value.get("toolCallId")).and_then(Value::as_str));
                self.interactions.set(
                    id.to_string(),
                    TranscriptInteraction {
                        interaction_id: id.to_string(),
                        interaction_kind,
                        tool_call_id: tool_call_id.map(str::to_string),
                        state: InteractionState::Pending,
                        request: request.cloned(),
                        response: None,
                    },
                );
            }
            "interaction.resolved" => {
                let payload = InteractionResolvedPayload::from_record(record);
                let Some(id) = payload.id.as_ref().and_then(Value::as_str) else {
                    return;
                };
                let Some(entity) = self.interactions.get(id).cloned() else {
                    return;
                };
                let response = payload.response.clone();
                // TS passes `undefined` when the field is absent: that is not
                // `null` for questions (answered) and has no decision for approvals.
                let state = match &response {
                    Some(value) => map_interaction_end_state(entity.interaction_kind, value),
                    None => match entity.interaction_kind {
                        InteractionKind::Question => InteractionState::Answered,
                        InteractionKind::Approval => InteractionState::Cancelled,
                    },
                };
                let mut next = entity;
                next.state = state;
                next.response = response;
                self.interactions.set(id.to_string(), next);
            }
            "turn.ended" => {
                let payload = TurnEndedPayload::from_record(record);
                let Some(turn_id) = payload.turnId.as_ref().and_then(js_number) else {
                    return;
                };
                self.ended_turns.set(JsNumber(turn_id), record.clone());
                if let Some(index) = strict_index_of(&self.pending_undo_anchor_turn_ids, turn_id) {
                    self.pending_undo_anchor_turn_ids.remove(index);
                }
            }
            "agent.turn.started" => {
                let Some(turn_id) = number_field(record, "turnId") else {
                    return;
                };
                let Some(at) = record_time_iso(record) else {
                    return;
                };
                if is_integer(turn_id) {
                    self.turn_started_times.set(JsNumber(turn_id), at);
                }
            }
            "turn.step.interrupted" => {
                let payload = TurnStepInterruptedPayload::from_record(record);
                let Some(turn_id) = payload.turnId.as_ref().and_then(js_number) else {
                    return;
                };
                let Some(step) = payload.step.as_ref().and_then(js_number) else {
                    return;
                };
                if payload.reason.as_ref().and_then(Value::as_str).is_none() {
                    return;
                }
                let key = JsNumber(turn_id);
                if !self.interrupted_steps.has(&key) {
                    self.interrupted_steps.set(key, OrderedMap::default());
                }
                if let Some(steps) = self.interrupted_steps.get_mut(&key) {
                    steps.set(JsNumber(step), record.clone());
                }
            }
            "turn.prompt" => {
                self.skip_cancelled_turn_ids();
                let payload = TurnPromptPayload::from_record(record);
                let payload_turn_id = payload.turnId.as_ref().and_then(js_number);
                let turn_id = payload_turn_id.unwrap_or(self.next_turn_id);
                if payload_turn_id.is_some() {
                    self.has_explicit_turn_id = true;
                }
                self.next_turn_id = js_math_max([self.next_turn_id, turn_id + 1.0]);
                self.turn_origins.set(JsNumber(turn_id), payload.origin.clone());
                if let Some(prompt_at) = record_time_iso(record) {
                    self.turn_prompt_times
                        .set(JsNumber(turn_id), prompt_at);
                }
                if let Some(prompt_id) = payload.promptId.as_ref().and_then(Value::as_str) {
                    self.turn_prompt_ids
                        .set(JsNumber(turn_id), prompt_id.to_string());
                }
                let origin = payload.origin.as_ref();
                if is_undo_anchor_turn_origin(origin) {
                    self.pending_undo_anchor_turn_ids.push(turn_id);
                }
                if !is_visible_turn_origin(origin) {
                    self.hidden_turn_ids.add(JsNumber(turn_id));
                }
            }
            _ => {}
        }
    }

    fn project(&self, base: &AgentTranscriptSnapshot) -> AgentTranscriptSnapshot {
        let mut projected_interactions = self.interactions.clone();
        for (_, entity) in projected_interactions.entries.iter_mut() {
            if entity.state == InteractionState::Pending {
                entity.state = InteractionState::Cancelled;
            }
        }

        let base_turns: Vec<&TranscriptTurn> = base
            .items
            .iter()
            .filter_map(|item| match item {
                TranscriptItem::Turn(turn) => Some(turn),
                _ => None,
            })
            .collect();
        let mut ordinal_by_prompt_id: OrderedMap<String, f64> = OrderedMap::default();
        for turn in &base_turns {
            if let Some(prompt_id) = &turn.trigger_prompt_id {
                ordinal_by_prompt_id.set(prompt_id.clone(), turn.ordinal);
            }
        }
        let mut claimed_ordinals: OrderedSet<JsNumber> = OrderedSet::default();
        let mut ordinal_by_raw_turn_id: OrderedMap<JsNumber, f64> = OrderedMap::default();
        let last_raw_turn_id = js_math_max(
            std::iter::once(self.next_turn_id - 1.0)
                .chain(self.ended_turns.keys().map(|key| key.0))
                .chain(self.interrupted_steps.keys().map(|key| key.0)),
        );
        let raw_turn_ids: Vec<f64> = (0..array_length(last_raw_turn_id + 1.0))
            .map(|index| index as f64)
            .filter(|turn_id| {
                !self.hidden_turn_ids.has(&JsNumber(*turn_id))
                    && (!self.has_explicit_turn_id
                        || self.turn_origins.has(&JsNumber(*turn_id))
                        || self.ended_turns.has(&JsNumber(*turn_id))
                        || self.interrupted_steps.has(&JsNumber(*turn_id)))
            })
            .collect();
        for turn_id in &raw_turn_ids {
            let prompt_id = self.turn_prompt_ids.get(&JsNumber(*turn_id));
            let matched_ordinal = prompt_id
                .and_then(|prompt_id| ordinal_by_prompt_id.get(prompt_id.as_str()).copied());
            if let Some(ordinal) = matched_ordinal {
                if !claimed_ordinals.has(&JsNumber(ordinal)) {
                    claimed_ordinals.add(JsNumber(ordinal));
                    ordinal_by_raw_turn_id.set(JsNumber(*turn_id), ordinal);
                }
            }
        }
        for turn_id in &raw_turn_ids {
            let key = JsNumber(*turn_id);
            if ordinal_by_raw_turn_id.has(&key) {
                continue;
            }
            let origin = self
                .turn_origins
                .get(&key)
                .and_then(|origin| origin.as_ref());
            let strict_origin = self.turn_origins.has(&key) && !is_undo_anchor_turn_origin(origin);
            if !strict_origin {
                continue;
            }
            let origin_kind = turn_origin_kind(&map_turn_origin(origin));
            let fallback_ordinal =
                claim_base_ordinal(&mut claimed_ordinals, &base_turns, &|candidate| {
                    candidate.trigger_prompt_id.is_none()
                        && turn_origin_kind(&candidate.origin) == origin_kind
                });
            if let Some(ordinal) = fallback_ordinal {
                ordinal_by_raw_turn_id.set(key, ordinal);
            }
        }
        for turn_id in &raw_turn_ids {
            let key = JsNumber(*turn_id);
            if ordinal_by_raw_turn_id.has(&key) {
                continue;
            }
            let prompt_id = self.turn_prompt_ids.get(&key);
            let origin = self
                .turn_origins
                .get(&key)
                .and_then(|origin| origin.as_ref());
            let strict_origin = self.turn_origins.has(&key) && !is_undo_anchor_turn_origin(origin);
            if prompt_id.is_none() || strict_origin {
                continue;
            }
            let empty_prompt_ordinal =
                claim_base_ordinal(&mut claimed_ordinals, &base_turns, &|candidate| {
                    candidate.trigger_prompt_id.is_none()
                        && turn_origin_kind(&candidate.origin) == "other"
                });
            if let Some(ordinal) = empty_prompt_ordinal {
                ordinal_by_raw_turn_id.set(key, ordinal);
            }
        }
        for turn_id in &raw_turn_ids {
            let key = JsNumber(*turn_id);
            if ordinal_by_raw_turn_id.has(&key) {
                continue;
            }
            let prompt_id = self.turn_prompt_ids.get(&key);
            let origin = self
                .turn_origins
                .get(&key)
                .and_then(|origin| origin.as_ref());
            let strict_origin = self.turn_origins.has(&key) && !is_undo_anchor_turn_origin(origin);
            if prompt_id.is_some() || strict_origin {
                continue;
            }
            if let Some(ordinal) =
                claim_base_ordinal(&mut claimed_ordinals, &base_turns, &|_| true)
            {
                ordinal_by_raw_turn_id.set(key, ordinal);
            }
        }

        let mut ended_by_ordinal: OrderedMap<JsNumber, Value> = OrderedMap::default();
        for (turn_id, record) in self.ended_turns.iter() {
            if let Some(ordinal) = ordinal_by_raw_turn_id.get(turn_id) {
                ended_by_ordinal.set(JsNumber(*ordinal), record.clone());
            }
        }
        let mut interrupted_by_ordinal: OrderedMap<JsNumber, OrderedMap<JsNumber, Value>> =
            OrderedMap::default();
        for (turn_id, steps) in self.interrupted_steps.iter() {
            if let Some(ordinal) = ordinal_by_raw_turn_id.get(turn_id) {
                interrupted_by_ordinal.set(JsNumber(*ordinal), steps.clone());
            }
        }

        let items: Vec<TranscriptItem> =
            if ended_by_ordinal.is_empty() && interrupted_by_ordinal.is_empty() {
                base.items.clone()
            } else {
                base.items
                    .iter()
                    .map(|item| {
                        let TranscriptItem::Turn(item) = item else {
                            return item.clone();
                        };
                        let record = ended_by_ordinal.get(&JsNumber(item.ordinal));
                        let interrupted = interrupted_by_ordinal.get(&JsNumber(item.ordinal));
                        if record.is_none() && interrupted.is_none() {
                            return TranscriptItem::Turn(item.clone());
                        }
                        let steps: Vec<TranscriptStep> = match interrupted {
                            None => item.steps.clone(),
                            Some(interrupted) => {
                                let mut hit_ordinals: OrderedSet<JsNumber> =
                                    OrderedSet::default();
                                let mut patched: Vec<TranscriptStep> = item
                                    .steps
                                    .iter()
                                    .map(|step| {
                                        let Some(hit_record) =
                                            interrupted.get(&JsNumber(step.ordinal))
                                        else {
                                            return step.clone();
                                        };
                                        let hit =
                                            TurnStepInterruptedPayload::from_record(hit_record);
                                        let Some(reason) =
                                            hit.reason.as_ref().and_then(Value::as_str)
                                        else {
                                            return step.clone();
                                        };
                                        hit_ordinals.add(JsNumber(step.ordinal));
                                        let mut next = step.clone();
                                        next.state = StepState::Interrupted;
                                        next.ended_at = record_time_iso(hit_record)
                                            .or_else(|| step.ended_at.clone());
                                        next.end_reason = Some(reason.to_string());
                                        next.end_message = hit
                                            .message
                                            .as_ref()
                                            .and_then(Value::as_str)
                                            .map(str::to_string);
                                        next
                                    })
                                    .collect();
                                for (step_ordinal, hit_record) in interrupted.iter() {
                                    if hit_ordinals.has(step_ordinal) {
                                        continue;
                                    }
                                    let hit =
                                        TurnStepInterruptedPayload::from_record(hit_record);
                                    let Some(reason) =
                                        hit.reason.as_ref().and_then(Value::as_str)
                                    else {
                                        continue;
                                    };
                                    patched.push(TranscriptStep {
                                        kind: "step",
                                        step_id: step_id(&item.turn_id, step_ordinal.0),
                                        turn_id: item.turn_id.clone(),
                                        ordinal: step_ordinal.0,
                                        state: StepState::Interrupted,
                                        frames: Vec::new(),
                                        started_at: None,
                                        ended_at: record_time_iso(hit_record),
                                        usage: None,
                                        finish_reason: None,
                                        llm_timing: None,
                                        retry: None,
                                        end_reason: Some(reason.to_string()),
                                        end_message: hit
                                            .message
                                            .as_ref()
                                            .and_then(Value::as_str)
                                            .map(str::to_string),
                                    });
                                }
                                patched.sort_by(|a, b| js_sort_compare(a.ordinal, b.ordinal));
                                patched
                            }
                        };
                        let Some(record) = record else {
                            let mut next = item.clone();
                            next.steps = steps;
                            return TranscriptItem::Turn(next);
                        };
                        let payload = TurnEndedPayload::from_record(record);
                        let mut next = item.clone();
                        next.steps = steps;
                        if let Some(state) = payload
                            .reason
                            .as_ref()
                            .and_then(Value::as_str)
                            .and_then(map_turn_end_state)
                        {
                            next.state = state;
                        }
                        if let Some(ended_at) = record_time_iso(record) {
                            next.ended_at = Some(ended_at);
                        }
                        if let Some(duration) = payload.durationMs.as_ref().and_then(js_number) {
                            next.duration_ms = Some(duration);
                        }
                        if let Some(error) =
                            read_turn_error_message(payload.error.as_ref())
                        {
                            next.error = Some(error);
                        }
                        TranscriptItem::Turn(next)
                    })
                    .collect()
            };

        let mut wire_id_by_ordinal: OrderedMap<JsNumber, f64> = OrderedMap::default();
        if self.has_explicit_turn_id {
            for (raw_turn_id, ordinal) in ordinal_by_raw_turn_id.iter() {
                wire_id_by_ordinal.set(JsNumber(*ordinal), raw_turn_id.0);
            }
        }
        let mut wedged_turn_ids: OrderedSet<JsNumber> = OrderedSet::default();
        if !wire_id_by_ordinal.is_empty() {
            let mut latest_prompt_turn_id: Option<f64> = None;
            for raw_turn_id in self.turn_origins.keys() {
                let raw = raw_turn_id.0;
                let replace = match latest_prompt_turn_id {
                    None => true,
                    Some(latest) => raw > latest,
                };
                if replace {
                    latest_prompt_turn_id = Some(raw);
                }
            }
            for raw_turn_id in self.turn_origins.keys() {
                let raw = raw_turn_id.0;
                if self.ended_turns.has(raw_turn_id) || self.active_cancel_turn_ids.has(raw_turn_id)
                {
                    continue;
                }
                let is_latest_active =
                    match (latest_prompt_turn_id, self.options.activeWireTurnId) {
                        (Some(latest), Some(active)) => raw == latest && raw == active,
                        _ => false,
                    };
                if is_latest_active {
                    continue;
                }
                wedged_turn_ids.add(*raw_turn_id);
            }
        }
        let realigned_items: Vec<TranscriptItem> = if wire_id_by_ordinal.is_empty() {
            items
        } else {
            let mut claimed: OrderedSet<JsNumber> = OrderedSet::default();
            for item in &items {
                if let TranscriptItem::Turn(turn) = item {
                    match wire_id_by_ordinal.get(&JsNumber(turn.ordinal)) {
                        None => claimed.add(JsNumber(turn.ordinal)),
                        Some(wire_id) if *wire_id == turn.ordinal => {
                            claimed.add(JsNumber(turn.ordinal))
                        }
                        Some(_) => {}
                    }
                }
            }
            items
                .iter()
                .map(|item| {
                    let TranscriptItem::Turn(item) = item else {
                        return item.clone();
                    };
                    let Some(wire_id) = wire_id_by_ordinal
                        .get(&JsNumber(item.ordinal))
                        .copied()
                    else {
                        return TranscriptItem::Turn(item.clone());
                    };
                    let mut ordinal = item.ordinal;
                    if wire_id != item.ordinal {
                        if !claimed.has(&JsNumber(wire_id)) {
                            ordinal = wire_id;
                        } else {
                            while claimed.has(&JsNumber(ordinal)) {
                                ordinal += 1.0;
                            }
                        }
                        claimed.add(JsNumber(ordinal));
                    }
                    let renumber = ordinal != item.ordinal;
                    let next_turn_id = if renumber {
                        export_turn_key(ordinal)
                    } else {
                        item.turn_id.clone()
                    };
                    let wedged = wedged_turn_ids.has(&JsNumber(wire_id));
                    let started_at = item
                        .started_at
                        .clone()
                        .or_else(|| self.turn_started_times.get(&JsNumber(wire_id)).cloned())
                        .or_else(|| self.turn_prompt_times.get(&JsNumber(wire_id)).cloned());
                    let steps = if renumber {
                        item.steps
                            .iter()
                            .map(|step| rename_turn_step(step, &item.turn_id, &next_turn_id))
                            .collect()
                    } else {
                        item.steps.clone()
                    };
                    let mut next = item.clone();
                    next.turn_id = next_turn_id;
                    next.ordinal = ordinal;
                    next.started_at = started_at;
                    if wedged {
                        next.state = TurnState::Failed;
                        next.wedged = Some(true);
                    }
                    next.steps = steps;
                    TranscriptItem::Turn(next)
                })
                .collect()
        };

        let mut restored_items: Vec<TranscriptItem> = if self.appended.is_empty() {
            realigned_items
        } else {
            let mut combined = realigned_items;
            combined.extend(self.appended.iter().cloned());
            combined
        };
        if !self.subagent_refs.is_empty() {
            restored_items = restored_items
                .into_iter()
                .map(|item| match item {
                    TranscriptItem::Turn(mut turn) => {
                        let steps = std::mem::take(&mut turn.steps);
                        turn.steps = steps
                            .into_iter()
                            .map(|mut step| {
                                let frames = std::mem::take(&mut step.frames);
                                step.frames = frames
                                    .into_iter()
                                    .map(|frame| match frame {
                                        TranscriptFrame::Tool(mut tool) => {
                                            let refs = self
                                                .subagent_refs
                                                .get(&tool.tool_call_id)
                                                .cloned();
                                            let Some(refs) = refs else {
                                                return TranscriptFrame::Tool(tool);
                                            };
                                            let mut entries: Vec<&SubagentRef> =
                                                refs.values().collect();
                                            entries.sort_by(|a, b| {
                                                js_sort_compare(
                                                    a.index.unwrap_or(0.0),
                                                    b.index.unwrap_or(0.0),
                                                )
                                            });
                                            tool.agent_refs = Some(
                                                entries
                                                    .iter()
                                                    .map(|entry| entry.r#ref.clone())
                                                    .collect(),
                                            );
                                            TranscriptFrame::Tool(tool)
                                        }
                                        other => other,
                                    })
                                    .collect();
                                step
                            })
                            .collect();
                        TranscriptItem::Turn(turn)
                    }
                    other => other,
                })
                .collect();
        }

        AgentTranscriptSnapshot {
            items: restored_items,
            tasks: self.tasks.values().cloned().collect(),
            interactions: projected_interactions.values().cloned().collect(),
            attachments: base.attachments.clone(),
            prompts: base.prompts.clone(),
            has_more_older: base.has_more_older,
        }
    }
}

impl WireFactsProjector for WireRecordFactsProjector {
    fn sync_base(&mut self, base: &AgentTranscriptSnapshot) {
        self.scan_base(base);
    }

    fn add(&mut self, record: &WireRecord) {
        self.apply_record(record);
    }

    fn result(&self, base: &AgentTranscriptSnapshot) -> AgentTranscriptSnapshot {
        self.project(base)
    }
}

pub fn fold_wire_record_facts(
    records: &[HistoryWireRecord],
    base: &AgentTranscriptSnapshot,
    options: WireRecordFactsProjectionOptions,
) -> AgentTranscriptSnapshot {
    let mut projector = create_wire_record_facts_projector(options);
    projector.sync_base(base);
    for record in records {
        projector.add(record);
    }
    projector.result(base)
}

pub fn create_wire_record_facts_projector(
    options: WireRecordFactsProjectionOptions,
) -> WireRecordFactsProjector {
    WireRecordFactsProjector::new(options)
}

fn claim_base_ordinal(
    claimed: &mut OrderedSet<JsNumber>,
    base_turns: &[&TranscriptTurn],
    predicate: &dyn Fn(&TranscriptTurn) -> bool,
) -> Option<f64> {
    for candidate in base_turns {
        if !claimed.has(&JsNumber(candidate.ordinal)) && predicate(*candidate) {
            claimed.add(JsNumber(candidate.ordinal));
            return Some(candidate.ordinal);
        }
    }
    None
}

fn rename_turn_step(
    step: &TranscriptStep,
    from_turn_id: &str,
    to_turn_id: &str,
) -> TranscriptStep {
    let from_prefix = format!("{from_turn_id}.");
    let step_id = match step.step_id.strip_prefix(&from_prefix) {
        Some(rest) => format!("{to_turn_id}.{rest}"),
        None => step.step_id.clone(),
    };
    let frame_prefix = format!("{}.", step.step_id);
    let mut next = step.clone();
    next.step_id = step_id.clone();
    next.turn_id = to_turn_id.to_string();
    next.frames = step
        .frames
        .iter()
        .map(|frame| match frame.frame_id().strip_prefix(&frame_prefix) {
            Some(rest) => with_frame_id(frame, format!("{step_id}.{rest}")),
            None => frame.clone(),
        })
        .collect();
    next
}

fn with_frame_id(frame: &TranscriptFrame, frame_id: String) -> TranscriptFrame {
    match frame {
        TranscriptFrame::Text(value) => {
            let mut next = value.clone();
            next.frame_id = frame_id;
            TranscriptFrame::Text(next)
        }
        TranscriptFrame::Thinking(value) => {
            let mut next = value.clone();
            next.frame_id = frame_id;
            TranscriptFrame::Thinking(next)
        }
        TranscriptFrame::Tool(value) => {
            let mut next = value.clone();
            next.frame_id = frame_id;
            TranscriptFrame::Tool(next)
        }
        TranscriptFrame::Notice(value) => {
            let mut next = value.clone();
            next.frame_id = frame_id;
            TranscriptFrame::Notice(next)
        }
    }
}

fn turn_origin_kind(origin: &TurnOrigin) -> &'static str {
    match origin {
        TurnOrigin::User { .. } => "user",
        TurnOrigin::Cron { .. } => "cron",
        TurnOrigin::Task { .. } => "task",
        TurnOrigin::Hook { .. } => "hook",
        TurnOrigin::Compaction { .. } => "compaction",
        TurnOrigin::Side { .. } => "side",
        TurnOrigin::Other { .. } => "other",
    }
}

fn task_state_from_str(state: &str) -> Option<TaskState> {
    match state {
        "running" => Some(TaskState::Running),
        "completed" => Some(TaskState::Completed),
        "failed" => Some(TaskState::Failed),
        "timed_out" => Some(TaskState::TimedOut),
        "killed" => Some(TaskState::Killed),
        "lost" => Some(TaskState::Lost),
        _ => None,
    }
}

fn record_type(record: &HistoryWireRecord) -> &str {
    record.get("type").and_then(Value::as_str).unwrap_or("")
}

fn string_field<'a>(record: &'a Value, key: &str) -> Option<&'a str> {
    record.get(key).and_then(Value::as_str)
}

fn number_field(record: &Value, key: &str) -> Option<f64> {
    match record.get(key) {
        Some(Value::Number(number)) => number.as_f64(),
        _ => None,
    }
}

/// JS `typeof value === 'number'`: any numeric JSON value, `NaN` included.
fn js_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        _ => None,
    }
}

fn read_turn_error_message(error: Option<&Value>) -> Option<String> {
    error?
        .get("message")?
        .as_str()
        .map(str::to_string)
}

fn record_time_iso(record: &HistoryWireRecord) -> Option<String> {
    match record.get("time") {
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|value| value.is_finite())
            .and_then(js_date_to_iso),
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

fn read_finite_number(raw: Option<&Value>) -> Option<f64> {
    match raw {
        Some(Value::Number(number)) => number.as_f64().filter(|value| value.is_finite()),
        _ => None,
    }
}

fn read_step_usage(raw: Option<&Value>) -> Option<StepUsage> {
    let usage = raw?.as_object()?;
    Some(StepUsage {
        input_other: read_finite_number(usage.get("inputOther"))?,
        output: read_finite_number(usage.get("output"))?,
        input_cache_read: read_finite_number(usage.get("inputCacheRead"))?,
        input_cache_creation: read_finite_number(usage.get("inputCacheCreation"))?,
    })
}

fn epoch_ms_to_iso(value: Option<&Value>) -> Option<String> {
    read_finite_number(value).and_then(js_date_to_iso)
}

fn payload_of(record: &HistoryWireRecord) -> Value {
    match record {
        Value::Object(map) => {
            let mut payload = map.clone();
            payload.remove("type");
            payload.remove("time");
            Value::Object(payload)
        }
        // Only records with a string `type` reach a marker, so every real
        // record is an object; other values spread to an empty object in JS.
        _ => Value::Object(Map::new()),
    }
}

fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

fn is_safe_integer(value: f64) -> bool {
    is_integer(value) && value.abs() <= 9_007_199_254_740_991.0
}

/// JS array `indexOf` / `===` matching (`NaN` never matches).
fn strict_index_of(values: &[f64], target: f64) -> Option<usize> {
    values.iter().position(|value| *value == target)
}

/// JS `Math.max`: `NaN` wins, and `-0` loses to `+0`.
fn js_math_max(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut result = f64::NEG_INFINITY;
    for value in values {
        if result.is_nan() || value.is_nan() {
            result = f64::NAN;
        } else if value > result
            || (value == 0.0 && result == 0.0 && value.is_sign_positive())
        {
            result = value;
        }
    }
    result
}

/// JS `Array.from({ length })` length: `ToLength`, then the array-length
/// ceiling. Values beyond `2^32 - 1` throw a RangeError in JS; yielding no
/// ids keeps the fold from allocating without bound.
fn array_length(value: f64) -> usize {
    if value.is_nan() || value <= 0.0 {
        return 0;
    }
    let floored = value.floor();
    if floored > u32::MAX as f64 {
        return 0;
    }
    floored as usize
}

/// `Array.prototype.sort` comparator semantics: `a - b`, where a `NaN`
/// result is treated as `+0`.
fn js_sort_compare(a: f64, b: f64) -> std::cmp::Ordering {
    let diff = a - b;
    if diff > 0.0 {
        std::cmp::Ordering::Greater
    } else if diff < 0.0 {
        std::cmp::Ordering::Less
    } else {
        std::cmp::Ordering::Equal
    }
}

fn marker_sequence(marker_id: &str) -> Option<f64> {
    let digits = marker_id.strip_prefix('m')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(digits.parse::<f64>().unwrap_or(f64::INFINITY))
}

/// ECMAScript `new Date(time).toISOString()` for a finite number. Out of the
/// `TimeClip` range the TS call throws a RangeError; here no timestamp is
/// produced instead.
fn js_date_to_iso(time: f64) -> Option<String> {
    const MAX_TIME: f64 = 8_640_000_000_000_000.0;
    if !time.is_finite() || time.abs() > MAX_TIME {
        return None;
    }
    let ms_total = time.trunc() as i64;
    let days = ms_total.div_euclid(86_400_000);
    let ms_of_day = ms_total.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = ms_of_day / 3_600_000;
    let minute = (ms_of_day / 60_000) % 60;
    let second = (ms_of_day / 1_000) % 60;
    let millis = ms_of_day % 1_000;
    let year_text = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else if year < 0 {
        format!("-{:06}", -year)
    } else {
        format!("+{year:06}")
    };
    Some(format!(
        "{year_text}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    ))
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::transcript::src::model::frame::{
        AgentRefRole, ToolCallFrame, ToolFrameState,
    };
    use serde_json::json;

    fn empty_snapshot() -> AgentTranscriptSnapshot {
        AgentTranscriptSnapshot {
            items: Vec::new(),
            tasks: Vec::new(),
            interactions: Vec::new(),
            attachments: Vec::new(),
            prompts: Vec::new(),
            has_more_older: None,
        }
    }

    fn user_origin() -> TurnOrigin {
        TurnOrigin::User { payload: None }
    }

    fn turn(
        turn_id: &str,
        ordinal: f64,
        trigger: Option<&str>,
        origin: TurnOrigin,
        state: TurnState,
    ) -> TranscriptTurn {
        TranscriptTurn {
            kind: "turn",
            turn_id: turn_id.into(),
            trigger_prompt_id: trigger.map(str::to_string),
            ordinal,
            state,
            origin,
            prompt: None,
            attachment_ids: None,
            steps: Vec::new(),
            started_at: None,
            ended_at: None,
            usage: None,
            duration_ms: None,
            error: None,
            wedged: None,
        }
    }

    fn snapshot_with_turns(turns: Vec<TranscriptTurn>) -> AgentTranscriptSnapshot {
        let mut snapshot = empty_snapshot();
        snapshot.items = turns.into_iter().map(TranscriptItem::Turn).collect();
        snapshot
    }

    fn base_step(step_id: &str, turn_id: &str, ordinal: f64) -> TranscriptStep {
        TranscriptStep {
            kind: "step",
            step_id: step_id.into(),
            turn_id: turn_id.into(),
            ordinal,
            state: StepState::Completed,
            frames: Vec::new(),
            started_at: None,
            ended_at: None,
            usage: None,
            finish_reason: None,
            llm_timing: None,
            retry: None,
            end_reason: None,
            end_message: None,
        }
    }

    fn tool_frame(frame_id: &str, tool_call_id: &str) -> TranscriptFrame {
        TranscriptFrame::Tool(ToolCallFrame {
            kind: "tool",
            frame_id: frame_id.into(),
            tool_call_id: tool_call_id.into(),
            name: "tool".into(),
            view: None,
            state: ToolFrameState::Done,
            input: None,
            output: None,
            display: None,
            error: None,
            input_text: None,
            progress: None,
            task_id: None,
            approval_id: None,
            agent_refs: None,
        })
    }

    #[core::prelude::v1::test]
    fn record_helpers_match_js_coercions() {
        assert_eq!(
            record_time_iso(&json!({ "time": 0 })),
            Some("1970-01-01T00:00:00.000Z".to_string())
        );
        assert_eq!(
            record_time_iso(&json!({ "time": "raw" })),
            Some("raw".to_string())
        );
        assert_eq!(record_time_iso(&json!({ "time": null })), None);
        assert_eq!(record_time_iso(&json!({})), None);
        assert_eq!(
            payload_of(&json!({ "type": "x", "time": 1, "a": 2 })),
            json!({ "a": 2 })
        );
        assert_eq!(read_finite_number(Some(&json!(1.5))), Some(1.5));
        assert_eq!(read_finite_number(Some(&json!("1"))), None);
        assert_eq!(
            read_step_usage(Some(
                &json!({ "inputOther": 1, "output": 2, "inputCacheRead": 3, "inputCacheCreation": 4 })
            )),
            Some(StepUsage {
                input_other: 1.0,
                output: 2.0,
                input_cache_read: 3.0,
                input_cache_creation: 4.0,
            })
        );
        assert_eq!(
            read_step_usage(Some(&json!({ "inputOther": 1, "output": 2, "inputCacheRead": 3 }))),
            None
        );
        assert_eq!(
            read_turn_error_message(Some(&json!({ "message": "boom" }))),
            Some("boom".to_string())
        );
        assert_eq!(read_turn_error_message(Some(&json!(null))), None);
        assert_eq!(read_turn_error_message(Some(&json!(["m"]))), None);
        assert_eq!(js_date_to_iso(1_700_000_000_123.9), Some("2023-11-14T22:13:20.123Z".to_string()));
        assert_eq!(js_date_to_iso(253_402_300_800_000.0), Some("+010000-01-01T00:00:00.000Z".to_string()));
        assert_eq!(js_date_to_iso(9.0e15), None);
        assert!(js_math_max([3.0, f64::NAN, 1.0]).is_nan());
        assert!(js_math_max([-0.0, 0.0]).is_sign_positive());
        assert_eq!(array_length(f64::NAN), 0);
        assert_eq!(array_length(-1.0), 0);
        assert_eq!(array_length(2.9), 2);
        assert_eq!(marker_sequence("m12"), Some(12.0));
        assert_eq!(marker_sequence("m"), None);
        assert_eq!(marker_sequence("x1"), None);
        assert_eq!(TASK_STATES.len(), 6);
        for value in TASK_STATES {
            assert!(task_state_from_str(value).is_some());
        }
    }

    #[core::prelude::v1::test]
    fn markers_continue_base_sequence_and_strip_type_and_time() {
        let mut base = empty_snapshot();
        base.items.push(TranscriptItem::Marker(TranscriptMarker {
            kind: "marker",
            marker_id: "m7".into(),
            marker: "hook".into(),
            payload: None,
            at: None,
        }));
        let records = vec![json!({ "type": "goal.update", "time": 0, "goal": { "id": "g1" } })];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        assert_eq!(folded.items.len(), 2);
        match &folded.items[1] {
            TranscriptItem::Marker(value) => {
                assert_eq!(value.marker_id, "m8");
                assert_eq!(value.marker, "goal");
                assert_eq!(value.at.as_deref(), Some("1970-01-01T00:00:00.000Z"));
                assert_eq!(value.payload, Some(json!({ "goal": { "id": "g1" } })));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn plan_revision_resolves_key_and_falls_back_to_path() {
        let resolver: Arc<ResolvePlanRevisionKey> = Arc::new(|key: &str| format!("resolved/{key}"));
        let options = WireRecordFactsProjectionOptions {
            resolvePlanRevisionKey: Some(resolver),
            ..Default::default()
        };
        let records = vec![
            json!({ "type": "plan.revision", "key": "k1", "id": "r1" }),
            json!({ "type": "plan.revision", "path": "direct.md" }),
            json!({ "type": "plan.revision", "sha256": "abc" }),
        ];
        let folded = fold_wire_record_facts(&records, &empty_snapshot(), options);
        let payloads: Vec<Value> = folded
            .items
            .iter()
            .filter_map(|item| match item {
                TranscriptItem::Marker(marker) => Some(marker.payload.clone().unwrap()),
                _ => None,
            })
            .collect();
        assert_eq!(
            payloads,
            vec![
                json!({ "id": "r1", "path": "resolved/k1" }),
                json!({ "path": "direct.md" }),
                json!({ "sha256": "abc" }),
            ]
        );
    }

    #[core::prelude::v1::test]
    fn ended_turn_patches_state_time_duration_and_error() {
        let base = snapshot_with_turns(vec![turn(
            "t0",
            0.0,
            Some("p0"),
            user_origin(),
            TurnState::Running,
        )]);
        let records = vec![
            json!({ "type": "turn.prompt", "turnId": 0, "promptId": "p0", "origin": { "kind": "user" }, "time": 1000 }),
            json!({ "type": "turn.ended", "turnId": 0, "reason": "completed", "durationMs": 42, "error": { "message": "boom" }, "time": 2000 }),
        ];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        match &folded.items[0] {
            TranscriptItem::Turn(value) => {
                assert_eq!(value.state, TurnState::Completed);
                assert_eq!(value.ended_at.as_deref(), Some("1970-01-01T00:00:02.000Z"));
                assert_eq!(value.duration_ms, Some(42.0));
                assert_eq!(value.error.as_deref(), Some("boom"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn prompt_without_end_wedges_the_turn_and_active_turn_is_exempt() {
        let base = snapshot_with_turns(vec![turn(
            "t0",
            0.0,
            Some("p0"),
            user_origin(),
            TurnState::Running,
        )]);
        let records = vec![json!({ "type": "turn.prompt", "turnId": 0, "promptId": "p0", "origin": { "kind": "user" } })];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        match &folded.items[0] {
            TranscriptItem::Turn(value) => {
                assert_eq!(value.state, TurnState::Failed);
                assert_eq!(value.wedged, Some(true));
            }
            other => panic!("unexpected {other:?}"),
        }
        let options = WireRecordFactsProjectionOptions {
            activeWireTurnId: Some(0.0),
            ..Default::default()
        };
        let folded = fold_wire_record_facts(&records, &base, options);
        match &folded.items[0] {
            TranscriptItem::Turn(value) => {
                assert_eq!(value.state, TurnState::Running);
                assert_eq!(value.wedged, None);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn interrupted_steps_patch_and_append_sorted() {
        let mut base_turn = turn("t0", 0.0, None, user_origin(), TurnState::Running);
        base_turn.steps = vec![base_step("t0.2", "t0", 2.0)];
        let base = snapshot_with_turns(vec![base_turn]);
        let records = vec![
            json!({ "type": "turn.prompt", "turnId": 0, "origin": { "kind": "user" } }),
            json!({ "type": "turn.step.interrupted", "turnId": 0, "step": 2, "reason": "user", "message": "m2", "time": 5 }),
            json!({ "type": "turn.step.interrupted", "turnId": 0, "step": 0, "reason": "timeout", "time": 6 }),
            json!({ "type": "turn.step.interrupted", "turnId": 0, "step": 3 }),
        ];
        let options = WireRecordFactsProjectionOptions {
            activeWireTurnId: Some(0.0),
            ..Default::default()
        };
        let folded = fold_wire_record_facts(&records, &base, options);
        match &folded.items[0] {
            TranscriptItem::Turn(value) => {
                assert_eq!(value.state, TurnState::Running);
                assert_eq!(value.steps.len(), 2);
                assert_eq!(value.steps[0].step_id, "t0.0");
                assert_eq!(value.steps[0].state, StepState::Interrupted);
                assert_eq!(value.steps[0].end_reason.as_deref(), Some("timeout"));
                assert_eq!(value.steps[0].end_message, None);
                assert_eq!(value.steps[0].ended_at.as_deref(), Some("1970-01-01T00:00:00.006Z"));
                assert!(value.steps[0].frames.is_empty());
                assert_eq!(value.steps[1].step_id, "t0.2");
                assert_eq!(value.steps[1].state, StepState::Interrupted);
                assert_eq!(value.steps[1].end_reason.as_deref(), Some("user"));
                assert_eq!(value.steps[1].end_message.as_deref(), Some("m2"));
                assert_eq!(value.steps[1].ended_at.as_deref(), Some("1970-01-01T00:00:00.005Z"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn task_records_upsert_and_dedupe_task_refs() {
        let started = vec![
            json!({ "type": "task.started", "info": { "taskId": "t1", "kind": "process", "status": "running", "detached": false, "description": "d", "startedAt": 0 }, "outputTail": "x", "time": 0 }),
            json!({ "type": "task.started", "info": { "taskId": "t1", "kind": "process" } }),
        ];
        let folded = fold_wire_record_facts(&started, &empty_snapshot(), Default::default());
        assert_eq!(folded.tasks.len(), 1);
        assert_eq!(folded.tasks[0].kind, TaskKind::Shell);
        assert_eq!(folded.items.len(), 1);

        let mut records = started;
        records.push(json!({ "type": "task.terminated", "info": { "taskId": "t1", "status": "completed", "endedAt": 1000 }, "outputTail": "y" }));
        let folded = fold_wire_record_facts(&records, &empty_snapshot(), Default::default());
        assert_eq!(folded.tasks.len(), 1);
        let task = &folded.tasks[0];
        // `kind: mapTaskKind(info.kind)` is recomputed per record; the ended
        // record carries no kind, so the task kind becomes `other`.
        assert_eq!(task.kind, TaskKind::Other);
        assert_eq!(task.state, TaskState::Completed);
        assert!(!task.detached);
        assert_eq!(task.description.as_deref(), Some("d"));
        assert_eq!(task.output_tail, "y");
        assert_eq!(task.started_at.as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(task.ended_at.as_deref(), Some("1970-01-01T00:00:01.000Z"));
        assert_eq!(folded.items.len(), 1);
        match &folded.items[0] {
            TranscriptItem::TaskRef(value) => {
                assert_eq!(value.ref_id, "ref-t1");
                assert_eq!(value.task_id, "t1");
                assert_eq!(value.at.as_deref(), Some("1970-01-01T00:00:00.000Z"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn subagent_spawn_completion_and_agent_refs() {
        let mut base_turn = turn("t0", 0.0, None, user_origin(), TurnState::Completed);
        let mut step = base_step("t0.0", "t0", 0.0);
        step.frames = vec![tool_frame("t0.0.f1", "call1"), tool_frame("t0.0.f2", "other")];
        base_turn.steps = vec![step];
        let base = snapshot_with_turns(vec![base_turn]);
        let records = vec![
            json!({ "type": "subagent.spawned", "subagentId": "s1", "parentToolCallId": "call1", "taskId": "task1", "description": "desc", "runInBackground": true, "model": "m1", "swarmIndex": 2, "time": 0 }),
            json!({ "type": "subagent.completed", "subagentId": "s1", "resultSummary": "ok", "usage": { "inputOther": 1, "output": 2, "inputCacheRead": 3, "inputCacheCreation": 4 }, "time": 10 }),
        ];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        assert_eq!(folded.tasks.len(), 1);
        let task = &folded.tasks[0];
        assert_eq!(task.task_id, "task1");
        assert_eq!(task.kind, TaskKind::Subagent);
        assert_eq!(task.state, TaskState::Completed);
        assert_eq!(task.agent_id.as_deref(), Some("s1"));
        assert_eq!(task.model.as_deref(), Some("m1"));
        assert!(task.detached);
        assert_eq!(task.started_at.as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(task.ended_at.as_deref(), Some("1970-01-01T00:00:00.010Z"));
        assert_eq!(task.result_summary.as_deref(), Some("ok"));
        assert_eq!(task.usage.as_ref().unwrap().output, 2.0);
        match &folded.items[0] {
            TranscriptItem::Turn(value) => match &value.steps[0].frames[0] {
                TranscriptFrame::Tool(frame) => {
                    assert_eq!(
                        frame.agent_refs,
                        Some(vec![AgentRef {
                            agent_id: "s1".into(),
                            role: Some(AgentRefRole::Member),
                        }])
                    );
                }
                other => panic!("unexpected {other:?}"),
            },
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn spawn_placeholder_is_adopted_by_task_started() {
        let records = vec![
            json!({ "type": "subagent.spawned", "subagentId": "s1", "parentToolCallId": "call1", "description": "spawn-desc" }),
            json!({ "type": "task.started", "info": { "taskId": "task1", "kind": "agent", "agentId": "s1", "status": "running" } }),
        ];
        let folded = fold_wire_record_facts(&records, &empty_snapshot(), Default::default());
        assert_eq!(folded.tasks.len(), 1);
        let task = &folded.tasks[0];
        assert_eq!(task.task_id, "task1");
        assert_eq!(task.kind, TaskKind::Subagent);
        assert_eq!(task.agent_id.as_deref(), Some("s1"));
        assert_eq!(task.description.as_deref(), Some("spawn-desc"));
    }

    #[core::prelude::v1::test]
    fn queued_cancel_hides_the_turn_from_ended_patching() {
        let base = snapshot_with_turns(vec![turn(
            "t0",
            0.0,
            None,
            user_origin(),
            TurnState::Running,
        )]);
        let records = vec![
            json!({ "type": "turn.cancel", "target": "queued", "turnId": 0 }),
            json!({ "type": "turn.prompt", "turnId": 0, "origin": { "kind": "user" } }),
            json!({ "type": "turn.ended", "turnId": 0, "reason": "failed", "time": 0 }),
        ];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        match &folded.items[0] {
            TranscriptItem::Turn(value) => assert_eq!(value.state, TurnState::Running),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn active_cancel_pushes_one_interruption_marker() {
        let records = vec![
            json!({ "type": "turn.cancel", "target": "active", "turnId": 0, "reason": "user_cancelled" }),
            json!({ "type": "turn.cancel", "target": "active", "turnId": 0, "reason": "user_cancelled" }),
            json!({ "type": "turn.cancel", "target": "active", "turnId": -1, "reason": "user_cancelled" }),
            json!({ "type": "turn.cancel", "target": "active", "turnId": 1, "reason": "other" }),
        ];
        let folded = fold_wire_record_facts(&records, &empty_snapshot(), Default::default());
        let markers: Vec<&str> = folded
            .items
            .iter()
            .filter_map(|item| match item {
                TranscriptItem::Marker(marker) => Some(marker.marker.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(markers, vec!["interruption"]);
    }

    #[core::prelude::v1::test]
    fn undo_hides_turns_at_and_after_the_popped_anchor() {
        let base = snapshot_with_turns(vec![
            turn("t0", 0.0, Some("p0"), user_origin(), TurnState::Running),
            turn("t1", 1.0, Some("p1"), user_origin(), TurnState::Running),
        ]);
        let records = vec![
            json!({ "type": "turn.prompt", "turnId": 0, "origin": { "kind": "user" } }),
            json!({ "type": "context.append_message", "message": { "id": "p0", "role": "user", "origin": { "kind": "user" } } }),
            json!({ "type": "turn.prompt", "turnId": 1, "origin": { "kind": "user" } }),
            json!({ "type": "context.append_message", "message": { "id": "p1", "role": "user", "origin": { "kind": "user" } } }),
            json!({ "type": "turn.ended", "turnId": 0, "reason": "failed", "time": 0 }),
            json!({ "type": "turn.ended", "turnId": 1, "reason": "failed", "time": 0 }),
            json!({ "type": "context.undo", "count": 1 }),
        ];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        match (&folded.items[0], &folded.items[1]) {
            (TranscriptItem::Turn(first), TranscriptItem::Turn(second)) => {
                assert_eq!(first.state, TurnState::Failed);
                assert_eq!(second.state, TurnState::Running);
            }
            other => panic!("unexpected {other:?}"),
        }
        let records = vec![
            json!({ "type": "turn.prompt", "turnId": 0 }),
            json!({ "type": "context.append_message", "message": { "id": "p0", "role": "user" } }),
            json!({ "type": "context.clear" }),
            json!({ "type": "context.undo", "count": 5 }),
        ];
        let folded = fold_wire_record_facts(&records, &base, Default::default());
        assert_eq!(folded.items.len(), 2);
    }

    #[core::prelude::v1::test]
    fn interactions_resolve_and_pending_fall_back_to_cancelled() {
        let records = vec![
            json!({ "type": "interaction.request", "id": "i1", "kind": "approval", "toolCallId": "c1", "request": { "toolCallId": "c2", "prompt": "p" } }),
            json!({ "type": "interaction.request", "id": "i2", "kind": "question", "request": { "toolCallId": "c3" } }),
            json!({ "type": "interaction.request", "id": "i3", "kind": "other" }),
            json!({ "type": "interaction.resolved", "id": "i1", "response": { "decision": "approved" } }),
            json!({ "type": "interaction.resolved", "id": "missing", "response": {} }),
        ];
        let folded = fold_wire_record_facts(&records, &empty_snapshot(), Default::default());
        assert_eq!(folded.interactions.len(), 2);
        assert_eq!(folded.interactions[0].interaction_id, "i1");
        assert_eq!(folded.interactions[0].state, InteractionState::Approved);
        assert_eq!(folded.interactions[0].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(
            folded.interactions[0].request,
            Some(json!({ "toolCallId": "c2", "prompt": "p" }))
        );
        assert_eq!(folded.interactions[1].interaction_id, "i2");
        assert_eq!(folded.interactions[1].state, InteractionState::Cancelled);
        assert_eq!(folded.interactions[1].tool_call_id.as_deref(), Some("c3"));
    }

    #[core::prelude::v1::test]
    fn rename_turn_step_rewrites_step_and_frame_ids() {
        let mut step = base_step("t0.1", "t0", 1.0);
        step.frames = vec![tool_frame("t0.1.f1", "call"), tool_frame("other.f9", "call2")];
        let renamed = rename_turn_step(&step, "t0", "t5");
        assert_eq!(renamed.step_id, "t5.1");
        assert_eq!(renamed.turn_id, "t5");
        assert_eq!(renamed.frames[0].frame_id(), "t5.1.f1");
        assert_eq!(renamed.frames[1].frame_id(), "other.f9");
    }
}
