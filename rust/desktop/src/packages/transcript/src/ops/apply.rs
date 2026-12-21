//! Port of `packages/transcript/src/ops/apply.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{HashMap, HashSet};

use crate::prelude::*;
use crate::packages::transcript::src::model::attachment::{AttachmentSource, TranscriptAttachment};
use crate::packages::transcript::src::model::frame::{
    AgentRef, NoticeFrame, NoticeFrameLevel, TextFrame, TextFrameRole, ThinkingFrame, ToolCallFrame,
    ToolFrameProgress, ToolFrameState, TranscriptFrame, TranscriptUserOrigin,
};
use crate::packages::transcript::src::model::ids::{turn_ordinal, StepId, TurnId};
use crate::packages::transcript::src::model::interaction::{InteractionState, TranscriptInteraction};
use crate::packages::transcript::src::model::item::{item_id, TranscriptItem, TranscriptMarker, TranscriptTaskRef};
use crate::packages::transcript::src::model::prompt::{TranscriptPrompt, TranscriptPromptStatus};
use crate::packages::transcript::src::model::task::{TaskKind, TaskState, TranscriptTask};
use crate::packages::transcript::src::model::turn::{
    StepRetry, StepState, StepTiming, StepUsage, TranscriptStep, TranscriptTurn, TranscriptUsage,
    TurnOrigin, TurnState,
};
use crate::packages::transcript::src::ops::operation::{
    AgentTranscriptSnapshot, AppendOp, AppendTarget, StepHeader, TranscriptOperation, TurnHeader,
};

pub const TS_SOURCE: &str = "packages/transcript/src/ops/apply.ts";
pub const TS_LINES: usize = 660;

pub const TS_FUNCTIONS: &[&str] = &["appendAtOffset"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("AgentState", "interface"),
    ("EMPTY_AGENT_STATE", "const"),
    ("ApplyOpResult", "interface"),
    ("TranscriptDocumentInit", "interface"),
    ("TranscriptDocument", "class"),
    ("appendAtOffset", "function"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptMap<T> {
    entries: Vec<(String, T)>,
}

impl<T> TranscriptMap<T> {
    pub const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, T)>) -> Self {
        let mut map = Self::new();
        for (key, value) in pairs {
            map.set(key, value);
        }
        map
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[(String, T)] {
        &self.entries
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl Iterator<Item = &(String, T)> {
        self.entries.iter()
    }

    pub fn get(&self, key: &str) -> Option<&T> {
        self.entries.iter().find(|(existing, _)| existing == key).map(|(_, value)| value)
    }

    pub fn set(&mut self, key: String, value: T) {
        if let Some((_, existing)) = self.entries.iter_mut().find(|(existing, _)| *existing == key) {
            *existing = value;
        } else {
            self.entries.push((key, value));
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<T> {
        let index = self.entries.iter().position(|(existing, _)| existing == key)?;
        Some(self.entries.remove(index).1)
    }
}

impl<T: Clone> TranscriptMap<T> {
    pub fn values_cloned(&self) -> Vec<T> {
        self.values().cloned().collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentState {
    pub items: Vec<TranscriptItem>,
    pub tasks: TranscriptMap<TranscriptTask>,
    pub interactions: TranscriptMap<TranscriptInteraction>,
    pub attachments: TranscriptMap<TranscriptAttachment>,
    pub prompts: TranscriptMap<TranscriptPrompt>,
    pub pending_interactions: Vec<String>,
    pub has_more_older: bool,
}

pub const EMPTY_AGENT_STATE: AgentState = AgentState {
    items: Vec::new(),
    tasks: TranscriptMap::new(),
    interactions: TranscriptMap::new(),
    attachments: TranscriptMap::new(),
    prompts: TranscriptMap::new(),
    pending_interactions: Vec::new(),
    has_more_older: false,
};

#[derive(Clone, Debug, PartialEq)]
pub struct AppendTextGap {
    pub expected: f64,
    pub got: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApplyOpResult {
    pub changed: bool,
    pub gap: Option<AppendTextGap>,
}

impl ApplyOpResult {
    fn unchanged() -> Self {
        Self { changed: false, gap: None }
    }

    fn changed() -> Self {
        Self { changed: true, gap: None }
    }

    fn gap(expected: f64, got: f64) -> Self {
        Self { changed: false, gap: Some(AppendTextGap { expected, got }) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscriptDocumentInit {
    pub items: Vec<TranscriptItem>,
    pub tasks: Vec<TranscriptTask>,
    pub interactions: Vec<TranscriptInteraction>,
    pub attachments: Vec<TranscriptAttachment>,
    pub prompts: Option<Vec<TranscriptPrompt>>,
    pub pending_interactions: Option<Vec<String>>,
    pub has_more_older: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotWindow {
    pub tail_turns: f64,
}

pub struct TranscriptDocument {
    spine: Vec<TranscriptItem>,
    index_by_id: HashMap<String, usize>,
    entries: HashMap<String, TranscriptItem>,
    tasks: TranscriptMap<TranscriptTask>,
    interactions: TranscriptMap<TranscriptInteraction>,
    attachments: TranscriptMap<TranscriptAttachment>,
    prompts: TranscriptMap<TranscriptPrompt>,
    pending_interactions: Vec<String>,
    has_more_older: bool,
}

impl Default for TranscriptDocument {
    fn default() -> Self {
        Self::new(None)
    }
}

impl TranscriptDocument {
    pub fn new(init: Option<TranscriptDocumentInit>) -> Self {
        let mut document = Self {
            spine: Vec::new(),
            index_by_id: HashMap::new(),
            entries: HashMap::new(),
            tasks: TranscriptMap::new(),
            interactions: TranscriptMap::new(),
            attachments: TranscriptMap::new(),
            prompts: TranscriptMap::new(),
            pending_interactions: Vec::new(),
            has_more_older: false,
        };
        let Some(init) = init else {
            return document;
        };
        document.spine = init.items.clone();
        document.entries = init
            .items
            .iter()
            .map(|item| (item_id(item), item.clone()))
            .collect();
        document.reindex();
        document.tasks = TranscriptMap::from_pairs(
            init.tasks.into_iter().map(|task| (task.task_id.clone(), task)),
        );
        document.interactions = TranscriptMap::from_pairs(
            init.interactions
                .into_iter()
                .map(|interaction| (interaction.interaction_id.clone(), interaction)),
        );
        document.attachments = TranscriptMap::from_pairs(
            init.attachments
                .into_iter()
                .map(|attachment| (attachment.attachment_id.clone(), attachment)),
        );
        document.prompts = TranscriptMap::from_pairs(
            init.prompts
                .unwrap_or_default()
                .into_iter()
                .map(|prompt| (prompt.prompt_id.clone(), prompt)),
        );
        document.pending_interactions = init.pending_interactions.unwrap_or_default();
        document.has_more_older = init.has_more_older.unwrap_or(false);
        document
    }

    pub fn items(&self) -> &[TranscriptItem] {
        &self.spine
    }

    pub fn tasks(&self) -> &TranscriptMap<TranscriptTask> {
        &self.tasks
    }

    pub fn interactions(&self) -> &TranscriptMap<TranscriptInteraction> {
        &self.interactions
    }

    pub fn attachments(&self) -> &TranscriptMap<TranscriptAttachment> {
        &self.attachments
    }

    pub fn prompts(&self) -> &TranscriptMap<TranscriptPrompt> {
        &self.prompts
    }

    pub fn pending_interactions(&self) -> &[String] {
        &self.pending_interactions
    }

    pub fn has_more_older(&self) -> bool {
        self.has_more_older
    }

    pub fn get_turn(&self, turn_id: &str) -> Option<&TranscriptTurn> {
        match self.entries.get(turn_id) {
            Some(TranscriptItem::Turn(turn)) => Some(turn),
            _ => None,
        }
    }

    pub fn read(&self) -> AgentState {
        AgentState {
            items: self.spine.clone(),
            tasks: self.tasks.clone(),
            interactions: self.interactions.clone(),
            attachments: self.attachments.clone(),
            prompts: self.prompts.clone(),
            pending_interactions: self.pending_interactions.clone(),
            has_more_older: self.has_more_older,
        }
    }

    pub fn snapshot(&self, window: Option<SnapshotWindow>) -> AgentTranscriptSnapshot {
        let mut items = self.spine.clone();
        let mut has_more_older = self.has_more_older;
        if let Some(window) = window {
            let turn_count = items
                .iter()
                .filter(|entry| matches!(entry, TranscriptItem::Turn(_)))
                .count() as f64;
            if turn_count > window.tail_turns {
                let skip = turn_count - window.tail_turns;
                let mut kept = Vec::new();
                let mut seen = 0.0;
                for entry in &items {
                    if matches!(entry, TranscriptItem::Turn(_)) {
                        seen += 1.0;
                        if seen <= skip {
                            continue;
                        }
                        kept.push(entry.clone());
                    } else if seen > skip {
                        kept.push(entry.clone());
                    }
                }
                items = kept;
                has_more_older = true;
            }
        }
        AgentTranscriptSnapshot {
            items,
            tasks: self.tasks.values_cloned(),
            interactions: self.interactions.values_cloned(),
            attachments: self.attachments.values_cloned(),
            prompts: self.prompts.values_cloned(),
            has_more_older: Some(has_more_older),
        }
    }

    pub fn prepend_window(&mut self, items: &[TranscriptItem], has_more_older: bool) -> bool {
        let fresh: Vec<TranscriptItem> = items
            .iter()
            .filter(|item| !self.entries.contains_key(&item_id(item)))
            .cloned()
            .collect();
        if fresh.is_empty() {
            if has_more_older == self.has_more_older {
                return false;
            }
            self.has_more_older = has_more_older;
            return true;
        }
        for item in &fresh {
            self.entries.insert(item_id(item), item.clone());
        }
        let mut spine = fresh;
        spine.extend(self.spine.iter().cloned());
        self.spine = spine;
        self.reindex();
        self.has_more_older = has_more_older;
        true
    }

    pub fn apply(&mut self, op: &TranscriptOperation) -> ApplyOpResult {
        match op {
            TranscriptOperation::Reset(op) => self.apply_reset(&op.snapshot),
            TranscriptOperation::TurnUpsert(op) => self.apply_turn_upsert(&op.turn),
            TranscriptOperation::StepUpsert(op) => self.apply_step_upsert(&op.turn_id, &op.step),
            TranscriptOperation::FrameUpsert(op) => {
                self.apply_frame_upsert(&op.turn_id, &op.step_id, &op.frame)
            }
            TranscriptOperation::Append(op) => self.apply_append(op),
            TranscriptOperation::MarkerUpsert(op) => {
                let item = TranscriptItem::Marker(op.item.clone());
                self.apply_item_upsert(item, &op.item.marker_id, op.before_turn)
            }
            TranscriptOperation::TaskRefUpsert(op) => {
                let item = TranscriptItem::TaskRef(op.item.clone());
                self.apply_item_upsert(item, &op.item.ref_id, op.before_turn)
            }
            TranscriptOperation::TaskUpsert(op) => self.apply_task_upsert(&op.task),
            TranscriptOperation::InteractionUpsert(op) => {
                self.apply_interaction_upsert(&op.interaction)
            }
            TranscriptOperation::AttachmentUpsert(op) => {
                self.apply_attachment_upsert(&op.attachment)
            }
            TranscriptOperation::PromptUpsert(op) => self.apply_prompt_upsert(&op.prompt),
            TranscriptOperation::ItemsRemove(op) => self.apply_items_remove(&op.ids),
        }
    }

    fn reindex(&mut self) {
        self.index_by_id.clear();
        for (index, item) in self.spine.iter().enumerate() {
            self.index_by_id.insert(item_id(item), index);
        }
    }

    fn patch_cached_item(&mut self, id: &str, item: TranscriptItem) -> bool {
        let Some(&at) = self.index_by_id.get(id) else {
            return false;
        };
        self.spine[at] = item;
        true
    }

    fn insert_entry(&mut self, id: &str, item: TranscriptItem, before_turn: Option<f64>) {
        let mut at = self.spine.len();
        if let Some(before_turn) = before_turn {
            for (index, entry) in self.spine.iter().enumerate() {
                if let TranscriptItem::Turn(turn) = entry {
                    if turn.ordinal >= before_turn {
                        at = index;
                        break;
                    }
                }
            }
        }
        self.spine.insert(at, item.clone());
        self.entries.insert(id.to_string(), item);
        self.reindex();
    }

    fn insert_turn(&mut self, turn: TranscriptTurn) {
        let mut at = self.spine.len();
        for (index, entry) in self.spine.iter().enumerate() {
            if let TranscriptItem::Turn(existing) = entry {
                if existing.ordinal > turn.ordinal {
                    at = index;
                    break;
                }
            }
        }
        let turn_id = turn.turn_id.clone();
        let item = TranscriptItem::Turn(turn);
        self.spine.insert(at, item.clone());
        self.entries.insert(turn_id, item);
        self.reindex();
    }

    fn replace_turn(&mut self, turn_id: &str, turn: TranscriptTurn) {
        let item = TranscriptItem::Turn(turn);
        self.entries.insert(turn_id.to_string(), item.clone());
        if !self.patch_cached_item(turn_id, item) {
            self.reindex();
        }
    }

    fn apply_reset(&mut self, snapshot: &AgentTranscriptSnapshot) -> ApplyOpResult {
        let pending: Vec<String> = snapshot
            .interactions
            .iter()
            .filter(|interaction| interaction.state == InteractionState::Pending)
            .map(|interaction| interaction.interaction_id.clone())
            .collect();
        self.spine = snapshot.items.clone();
        self.entries = snapshot
            .items
            .iter()
            .map(|item| (item_id(item), item.clone()))
            .collect();
        self.reindex();
        self.tasks = TranscriptMap::from_pairs(
            snapshot.tasks.iter().map(|task| (task.task_id.clone(), task.clone())),
        );
        self.interactions = TranscriptMap::from_pairs(
            snapshot
                .interactions
                .iter()
                .map(|interaction| (interaction.interaction_id.clone(), interaction.clone())),
        );
        self.attachments = TranscriptMap::from_pairs(
            snapshot
                .attachments
                .iter()
                .map(|attachment| (attachment.attachment_id.clone(), attachment.clone())),
        );
        self.prompts = TranscriptMap::from_pairs(
            snapshot
                .prompts
                .iter()
                .map(|prompt| (prompt.prompt_id.clone(), prompt.clone())),
        );
        self.pending_interactions = pending;
        self.has_more_older = snapshot.has_more_older.unwrap_or(false);
        ApplyOpResult::changed()
    }

    fn apply_turn_upsert(&mut self, header: &TurnHeader) -> ApplyOpResult {
        if let Some(existing) = self.get_turn(&header.turn_id).cloned() {
            if turn_equals(&existing, header) {
                return ApplyOpResult::unchanged();
            }
            let steps = existing.steps.clone();
            self.replace_turn(&header.turn_id, turn_header_to_turn(header, steps));
            return ApplyOpResult::changed();
        }
        self.insert_turn(turn_header_to_turn(header, Vec::new()));
        ApplyOpResult::changed()
    }

    fn apply_step_upsert(&mut self, turn_id: &TurnId, header: &StepHeader) -> ApplyOpResult {
        let existing = self.get_turn(turn_id).cloned();
        let turn = existing.clone().unwrap_or_else(|| skeleton_turn(turn_id));
        let step_index = turn.steps.iter().position(|step| step.step_id == header.step_id);
        let steps: Vec<TranscriptStep>;
        if let Some(index) = step_index {
            let current = &turn.steps[index];
            if step_equals(current, header) {
                return ApplyOpResult::unchanged();
            }
            steps = turn
                .steps
                .iter()
                .map(|step| {
                    if step.step_id == header.step_id {
                        step_from_header(header, step.frames.clone())
                    } else {
                        step.clone()
                    }
                })
                .collect();
        } else {
            let mut next = turn.steps.clone();
            next.push(step_from_header(header, Vec::new()));
            sort_steps_by_ordinal(&mut next);
            steps = next;
        }
        let mut next_turn = turn.clone();
        next_turn.steps = steps;
        if existing.is_none() {
            self.insert_turn(next_turn);
        } else {
            self.replace_turn(turn_id, next_turn);
        }
        ApplyOpResult::changed()
    }

    fn apply_frame_upsert(
        &mut self,
        turn_id: &TurnId,
        step_id: &StepId,
        frame: &TranscriptFrame,
    ) -> ApplyOpResult {
        let existing = self.get_turn(turn_id).cloned();
        let turn = existing.clone().unwrap_or_else(|| skeleton_turn(turn_id));
        let existing_step = turn.steps.iter().find(|entry| entry.step_id == *step_id).cloned();
        let step = existing_step.clone().unwrap_or_else(|| skeleton_step(step_id, turn_id));
        let frame_id = frame.frame_id();
        let frame_index = step.frames.iter().position(|candidate| candidate.frame_id() == frame_id);
        let frames: Vec<TranscriptFrame>;
        if let Some(index) = frame_index {
            let current = &step.frames[index];
            if frame_equals(current, frame) {
                return ApplyOpResult::unchanged();
            }
            frames = step
                .frames
                .iter()
                .map(|candidate| {
                    if candidate.frame_id() == frame_id {
                        frame.clone()
                    } else {
                        candidate.clone()
                    }
                })
                .collect();
        } else {
            let mut next = step.frames.clone();
            next.push(frame.clone());
            frames = next;
        }
        let mut next_step = step.clone();
        next_step.frames = frames;
        let steps: Vec<TranscriptStep> = if existing_step.is_none() {
            let mut next = turn.steps.clone();
            next.push(next_step);
            sort_steps_by_ordinal(&mut next);
            next
        } else {
            turn.steps
                .iter()
                .map(|entry| {
                    if entry.step_id == *step_id {
                        next_step.clone()
                    } else {
                        entry.clone()
                    }
                })
                .collect()
        };
        let mut next_turn = turn.clone();
        next_turn.steps = steps;
        if existing.is_none() {
            self.insert_turn(next_turn);
        } else {
            self.replace_turn(turn_id, next_turn);
        }
        ApplyOpResult::changed()
    }

    fn apply_append(&mut self, op: &AppendOp) -> ApplyOpResult {
        let AppendTarget::Frame { turn_id, step_id, frame_id } = &op.target else {
            return self.apply_task_append(op);
        };
        let Some(turn) = self.get_turn(turn_id).cloned() else {
            return ApplyOpResult::gap(0.0, op.offset);
        };
        let Some(step) = turn.steps.iter().find(|entry| entry.step_id == *step_id).cloned() else {
            return ApplyOpResult::gap(0.0, op.offset);
        };
        let Some(frame) = step.frames.iter().find(|entry| entry.frame_id() == frame_id).cloned() else {
            return ApplyOpResult::gap(0.0, op.offset);
        };
        let Some(text) = frame_text(&frame) else {
            return ApplyOpResult::gap(0.0, op.offset);
        };
        let merged = append_at_offset(text, op.offset, &op.text);
        if let Some(gap) = merged.gap {
            return ApplyOpResult::gap(gap.expected, gap.got);
        }
        if !merged.changed {
            return ApplyOpResult::unchanged();
        }
        let next_frame = match frame {
            TranscriptFrame::Text(mut frame) => {
                frame.text = merged.text;
                TranscriptFrame::Text(frame)
            }
            TranscriptFrame::Thinking(mut frame) => {
                frame.text = merged.text;
                TranscriptFrame::Thinking(frame)
            }
            other => other,
        };
        let mut next_step = step.clone();
        next_step.frames = step
            .frames
            .iter()
            .map(|entry| {
                if entry.frame_id() == frame_id {
                    next_frame.clone()
                } else {
                    entry.clone()
                }
            })
            .collect();
        let mut next_turn = turn.clone();
        next_turn.steps = turn
            .steps
            .iter()
            .map(|entry| {
                if entry.step_id == *step_id {
                    next_step.clone()
                } else {
                    entry.clone()
                }
            })
            .collect();
        self.replace_turn(turn_id, next_turn);
        ApplyOpResult::changed()
    }

    fn apply_task_append(&mut self, op: &AppendOp) -> ApplyOpResult {
        let AppendTarget::Task { task_id } = &op.target else {
            return ApplyOpResult::unchanged();
        };
        let task = self.tasks.get(task_id).cloned();
        let current = task
            .as_ref()
            .map(|task| task.output_tail.clone())
            .unwrap_or_default();
        let merged = append_at_offset(&current, op.offset, &op.text);
        if let Some(gap) = merged.gap {
            return ApplyOpResult::gap(gap.expected, gap.got);
        }
        if !merged.changed {
            return ApplyOpResult::unchanged();
        }
        let next_task = match task {
            Some(mut task) => {
                task.output_tail = merged.text;
                task
            }
            None => TranscriptTask {
                task_id: task_id.clone(),
                kind: TaskKind::Other,
                state: TaskState::Running,
                detached: false,
                description: None,
                agent_id: None,
                output_tail: merged.text,
                started_at: None,
                ended_at: None,
                result_summary: None,
                error: None,
                state_reason: None,
                usage: None,
                model: None,
                thinking_effort: None,
            },
        };
        self.tasks.set(task_id.clone(), next_task);
        ApplyOpResult::changed()
    }

    fn apply_item_upsert(&mut self, item: TranscriptItem, id: &str, before_turn: Option<f64>) -> ApplyOpResult {
        if let Some(existing) = self.entries.get(id).cloned() {
            if existing == item {
                return ApplyOpResult::unchanged();
            }
            self.entries.insert(id.to_string(), item.clone());
            if !self.patch_cached_item(id, item) {
                self.reindex();
            }
            return ApplyOpResult::changed();
        }
        self.insert_entry(id, item, before_turn);
        ApplyOpResult::changed()
    }

    fn apply_items_remove(&mut self, ids: &[String]) -> ApplyOpResult {
        let mut drop = HashSet::new();
        let mut drop_order = Vec::new();
        for id in ids {
            if drop.insert(id.clone()) {
                drop_order.push(id.clone());
            }
        }
        let kept: Vec<TranscriptItem> = self
            .spine
            .iter()
            .filter(|item| !drop.contains(&item_id(item)))
            .cloned()
            .collect();
        if kept.len() == self.spine.len() {
            return ApplyOpResult::unchanged();
        }
        let mut removed_turns: Vec<TranscriptTurn> = Vec::new();
        for id in &drop_order {
            if let Some(TranscriptItem::Turn(turn)) = self.entries.get(id) {
                removed_turns.push(turn.clone());
            }
        }
        self.spine = kept;
        for id in &drop_order {
            self.entries.remove(id);
        }
        self.reindex();
        if !removed_turns.is_empty() {
            let mut anchored_tool_call_ids = HashSet::new();
            for turn in &removed_turns {
                for step in &turn.steps {
                    for frame in &step.frames {
                        if let TranscriptFrame::Tool(frame) = frame {
                            anchored_tool_call_ids.insert(frame.tool_call_id.clone());
                        }
                    }
                }
            }
            let mut next_pending = self.pending_interactions.clone();
            let mut dead_entity_ids = Vec::new();
            for interaction in self.interactions.values() {
                if let Some(tool_call_id) = interaction.tool_call_id.as_ref() {
                    if anchored_tool_call_ids.contains(tool_call_id) {
                        dead_entity_ids.push(interaction.interaction_id.clone());
                        next_pending.retain(|id| id != &interaction.interaction_id);
                    }
                }
            }
            if !dead_entity_ids.is_empty() {
                for id in dead_entity_ids {
                    self.interactions.remove(&id);
                }
            }
            self.pending_interactions = next_pending;
        }
        ApplyOpResult::changed()
    }

    fn apply_task_upsert(&mut self, task: &TranscriptTask) -> ApplyOpResult {
        if let Some(current) = self.tasks.get(&task.task_id) {
            if task_equals(current, task) {
                return ApplyOpResult::unchanged();
            }
        }
        self.tasks.set(task.task_id.clone(), task.clone());
        ApplyOpResult::changed()
    }

    fn apply_interaction_upsert(&mut self, interaction: &TranscriptInteraction) -> ApplyOpResult {
        if let Some(current) = self.interactions.get(&interaction.interaction_id) {
            if interaction_equals(current, interaction) {
                return ApplyOpResult::unchanged();
            }
        }
        self.interactions.set(interaction.interaction_id.clone(), interaction.clone());
        if interaction.state == InteractionState::Pending {
            if !self.pending_interactions.contains(&interaction.interaction_id) {
                self.pending_interactions.push(interaction.interaction_id.clone());
            }
        } else if let Some(index) = self
            .pending_interactions
            .iter()
            .position(|id| id == &interaction.interaction_id)
        {
            self.pending_interactions.remove(index);
        }
        ApplyOpResult::changed()
    }

    fn apply_attachment_upsert(&mut self, attachment: &TranscriptAttachment) -> ApplyOpResult {
        if let Some(current) = self.attachments.get(&attachment.attachment_id) {
            if attachment_equals(current, attachment) {
                return ApplyOpResult::unchanged();
            }
        }
        self.attachments.set(attachment.attachment_id.clone(), attachment.clone());
        ApplyOpResult::changed()
    }

    fn apply_prompt_upsert(&mut self, prompt: &TranscriptPrompt) -> ApplyOpResult {
        if let Some(current) = self.prompts.get(&prompt.prompt_id) {
            if prompt_equals(current, prompt) {
                return ApplyOpResult::unchanged();
            }
        }
        self.prompts.set(prompt.prompt_id.clone(), prompt.clone());
        ApplyOpResult::changed()
    }
}

fn turn_header_to_turn(header: &TurnHeader, steps: Vec<TranscriptStep>) -> TranscriptTurn {
    TranscriptTurn {
        kind: "turn",
        turn_id: header.turn_id.clone(),
        trigger_prompt_id: header.trigger_prompt_id.clone(),
        ordinal: header.ordinal,
        state: header.state,
        origin: header.origin.clone(),
        prompt: header.prompt.clone(),
        attachment_ids: header.attachment_ids.clone(),
        steps,
        started_at: header.started_at.clone(),
        ended_at: header.ended_at.clone(),
        usage: header.usage.clone(),
        duration_ms: header.duration_ms,
        error: header.error.clone(),
        wedged: header.wedged,
    }
}

fn skeleton_turn(turn_id: &str) -> TranscriptTurn {
    TranscriptTurn {
        kind: "turn",
        turn_id: turn_id.to_string(),
        ordinal: turn_ordinal(turn_id),
        state: TurnState::Running,
        origin: TurnOrigin::Other { payload: None },
        trigger_prompt_id: None,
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

fn skeleton_step(step_id: &str, turn_id: &str) -> TranscriptStep {
    let start = turn_id.encode_utf16().count().saturating_add(1);
    let suffix = js_slice(step_id, start as f64, None);
    let parsed = suffix.trim().parse::<f64>().ok().filter(|value| value.is_finite()).unwrap_or(0.0);
    let ordinal = if parsed == 0.0 { 0.0 } else { parsed };
    TranscriptStep {
        kind: "step",
        step_id: step_id.to_string(),
        turn_id: turn_id.to_string(),
        ordinal,
        state: StepState::Running,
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

fn step_from_header(header: &StepHeader, frames: Vec<TranscriptFrame>) -> TranscriptStep {
    TranscriptStep {
        kind: "step",
        step_id: header.step_id.clone(),
        turn_id: header.turn_id.clone(),
        ordinal: header.ordinal,
        state: header.state,
        frames,
        started_at: header.started_at.clone(),
        ended_at: header.ended_at.clone(),
        usage: header.usage.clone(),
        finish_reason: header.finish_reason.clone(),
        llm_timing: header.llm_timing.clone(),
        retry: header.retry.clone(),
        end_reason: header.end_reason.clone(),
        end_message: header.end_message.clone(),
    }
}

fn sort_steps_by_ordinal(steps: &mut [TranscriptStep]) {
    steps.sort_by(|a, b| {
        let difference = a.ordinal - b.ordinal;
        if difference.is_nan() {
            std::cmp::Ordering::Equal
        } else if difference < 0.0 {
            std::cmp::Ordering::Less
        } else if difference > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

fn origin_kind(origin: &TurnOrigin) -> &'static str {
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

fn origin_payload(origin: &TurnOrigin) -> Option<&Value> {
    match origin {
        TurnOrigin::User { payload }
        | TurnOrigin::Cron { payload, .. }
        | TurnOrigin::Task { payload, .. }
        | TurnOrigin::Hook { payload }
        | TurnOrigin::Compaction { payload }
        | TurnOrigin::Side { payload }
        | TurnOrigin::Other { payload } => payload.as_ref(),
    }
}

fn turn_equals(turn: &TranscriptTurn, header: &TurnHeader) -> bool {
    turn.ordinal == header.ordinal
        && turn.trigger_prompt_id == header.trigger_prompt_id
        && turn.state == header.state
        && turn.prompt == header.prompt
        && turn.attachment_ids == header.attachment_ids
        && turn.started_at == header.started_at
        && turn.ended_at == header.ended_at
        && origin_kind(&turn.origin) == origin_kind(&header.origin)
        && origin_payload(&turn.origin) == origin_payload(&header.origin)
        && turn.usage == header.usage
        && turn.duration_ms == header.duration_ms
        && turn.error == header.error
        && turn.wedged == header.wedged
}

fn step_equals(step: &TranscriptStep, header: &StepHeader) -> bool {
    step.ordinal == header.ordinal
        && step.state == header.state
        && step.started_at == header.started_at
        && step.ended_at == header.ended_at
        && step.usage == header.usage
        && step.finish_reason == header.finish_reason
        && step.llm_timing == header.llm_timing
        && step.retry == header.retry
        && step.end_reason == header.end_reason
        && step.end_message == header.end_message
}

fn frame_text(frame: &TranscriptFrame) -> Option<&str> {
    match frame {
        TranscriptFrame::Text(frame) => Some(&frame.text),
        TranscriptFrame::Thinking(frame) => Some(&frame.text),
        _ => None,
    }
}

fn frame_equals(a: &TranscriptFrame, b: &TranscriptFrame) -> bool {
    match (a, b) {
        (TranscriptFrame::Text(a), TranscriptFrame::Text(b)) => {
            a.text == b.text
                && a.role == b.role
                && a.attachment_ids == b.attachment_ids
                && a.task_id == b.task_id
        }
        (TranscriptFrame::Thinking(a), TranscriptFrame::Thinking(b)) => a.text == b.text,
        (TranscriptFrame::Tool(a), TranscriptFrame::Tool(b)) => {
            a.state == b.state
                && a.tool_call_id == b.tool_call_id
                && a.name == b.name
                && a.view == b.view
                && a.input == b.input
                && a.output == b.output
                && a.display == b.display
                && a.error == b.error
                && a.input_text == b.input_text
                && a.progress == b.progress
                && a.task_id == b.task_id
                && a.approval_id == b.approval_id
                && a.agent_refs == b.agent_refs
        }
        (TranscriptFrame::Notice(a), TranscriptFrame::Notice(b)) => {
            a.message == b.message && a.level == b.level && a.detail == b.detail
        }
        _ => false,
    }
}

fn js_integer(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else if value.is_infinite() {
        value
    } else {
        value.trunc()
    }
}

fn js_slice(value: &str, start: f64, end: Option<f64>) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    let length = units.len() as f64;
    let normalize = |position: f64| {
        let position = js_integer(position);
        if position < 0.0 {
            (length + position).max(0.0)
        } else {
            position.min(length)
        }
    };
    let start = normalize(start);
    let end = end.map(normalize).unwrap_or(length);
    if end <= start {
        return String::new();
    }
    String::from_utf16_lossy(&units[start as usize..end as usize])
}

fn js_length(value: &str) -> f64 {
    value.encode_utf16().count() as f64
}

pub fn append_at_offset(
    local: &str,
    offset: f64,
    chunk: &str,
) -> AppendResult {
    let local_length = js_length(local);
    let chunk_length = js_length(chunk);
    if offset > local_length {
        return AppendResult {
            text: local.to_string(),
            changed: false,
            gap: Some(AppendTextGap { expected: local_length, got: offset }),
        };
    }
    if js_slice(local, offset, Some(offset + chunk_length)) == chunk {
        return AppendResult { text: local.to_string(), changed: false, gap: None };
    }
    let overlap = local_length - offset;
    if js_slice(local, offset, None) != js_slice(chunk, 0.0, Some(overlap)) {
        return AppendResult {
            text: local.to_string(),
            changed: false,
            gap: Some(AppendTextGap { expected: local_length, got: offset }),
        };
    }
    let novel = if overlap > 0.0 { js_slice(chunk, overlap, None) } else { chunk.to_string() };
    if js_length(&novel) == 0.0 {
        return AppendResult { text: local.to_string(), changed: false, gap: None };
    }
    AppendResult {
        text: format!("{}{}", js_slice(local, 0.0, Some(offset)), chunk),
        changed: true,
        gap: None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppendResult {
    pub text: String,
    pub changed: bool,
    pub gap: Option<AppendTextGap>,
}

fn interaction_equals(a: &TranscriptInteraction, b: &TranscriptInteraction) -> bool {
    a.interaction_kind == b.interaction_kind
        && a.tool_call_id == b.tool_call_id
        && a.state == b.state
        && a.request == b.request
        && a.response == b.response
}

fn attachment_equals(a: &TranscriptAttachment, b: &TranscriptAttachment) -> bool {
    a.media_type == b.media_type
        && a.name == b.name
        && a.size == b.size
        && a.source == b.source
        && a.placeholder == b.placeholder
}

fn prompt_equals(a: &TranscriptPrompt, b: &TranscriptPrompt) -> bool {
    a.status == b.status
        && a.user_message_id == b.user_message_id
        && a.content == b.content
        && a.created_at == b.created_at
        && a.finished_at == b.finished_at
        && a.steered_at == b.steered_at
}

fn task_equals(a: &TranscriptTask, b: &TranscriptTask) -> bool {
    a.kind == b.kind
        && a.state == b.state
        && a.detached == b.detached
        && a.description == b.description
        && a.agent_id == b.agent_id
        && a.output_tail == b.output_tail
        && a.started_at == b.started_at
        && a.ended_at == b.ended_at
        && a.result_summary == b.result_summary
        && a.error == b.error
        && a.state_reason == b.state_reason
        && a.usage == b.usage
        && a.model == b.model
        && a.thinking_effort == b.thinking_effort
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::transcript::src::ops::operation::{
        AppendOp, FrameUpsertOp, MarkerUpsertOp, StepUpsertOp, TurnUpsertOp,
    };

    fn header(turn_id: &str, ordinal: f64) -> TurnHeader {
        TurnHeader {
            kind: "turn",
            turn_id: turn_id.into(),
            trigger_prompt_id: None,
            ordinal,
            state: TurnState::Running,
            origin: TurnOrigin::Other { payload: None },
            prompt: None,
            attachment_ids: None,
            started_at: None,
            ended_at: None,
            usage: None,
            duration_ms: None,
            error: None,
            wedged: None,
        }
    }

    fn text_frame(id: &str, text: &str) -> TranscriptFrame {
        TranscriptFrame::Text(TextFrame {
            kind: "text",
            role: TextFrameRole::Assistant,
            frame_id: id.into(),
            text: text.into(),
            attachment_ids: None,
            task_id: None,
            prompt_ids: None,
            origin: None,
        })
    }

    #[core::prelude::v1::test]
    fn append_at_offset_handles_overlap_gap_and_utf16() {
        let merged = append_at_offset("hello", 2.0, "llo world");
        assert_eq!(merged.text, "hello world");
        assert!(merged.changed);
        let duplicate = append_at_offset("hello", 1.0, "ello");
        assert_eq!(duplicate.text, "hello");
        assert!(!duplicate.changed);
        let gap = append_at_offset("hi", 5.0, "x").gap.unwrap();
        assert_eq!(gap.expected, 2.0);
        assert_eq!(gap.got, 5.0);
        let conflict = append_at_offset("hello", 2.0, "xx").gap.unwrap();
        assert_eq!(conflict.expected, 5.0);
        assert_eq!(conflict.got, 2.0);
        let unicode = append_at_offset("a😀", 3.0, "b");
        assert_eq!(unicode.text, "a😀b");
    }

    #[core::prelude::v1::test]
    fn turn_step_frame_upserts_and_dedup() {
        let mut document = TranscriptDocument::new(None);
        let turn_op = TranscriptOperation::TurnUpsert(TurnUpsertOp {
            op: "turn.upsert",
            turn: header("t2", 2.0),
        });
        assert!(document.apply(&turn_op).changed);
        assert!(!document.apply(&turn_op).changed);
        let earlier = TranscriptOperation::TurnUpsert(TurnUpsertOp {
            op: "turn.upsert",
            turn: header("t1", 1.0),
        });
        assert!(document.apply(&earlier).changed);
        assert_eq!(item_id(&document.items()[0]), "t1");
        assert_eq!(item_id(&document.items()[1]), "t2");

        let step_op = TranscriptOperation::StepUpsert(StepUpsertOp {
            op: "step.upsert",
            turn_id: "t2".into(),
            step: StepHeader {
                kind: "step",
                step_id: "t2.1".into(),
                turn_id: "t2".into(),
                ordinal: 1.0,
                state: StepState::Running,
                started_at: None,
                ended_at: None,
                usage: None,
                finish_reason: None,
                llm_timing: None,
                retry: None,
                end_reason: None,
                end_message: None,
            },
        });
        assert!(document.apply(&step_op).changed);
        assert!(!document.apply(&step_op).changed);
        let frame_op = TranscriptOperation::FrameUpsert(FrameUpsertOp {
            op: "frame.upsert",
            turn_id: "t2".into(),
            step_id: "t2.1".into(),
            frame: text_frame("t2.1.f1", "hello"),
        });
        assert!(document.apply(&frame_op).changed);
        assert!(!document.apply(&frame_op).changed);
        let append_op = TranscriptOperation::Append(AppendOp {
            op: "append",
            target: AppendTarget::Frame {
                turn_id: "t2".into(),
                step_id: "t2.1".into(),
                frame_id: "t2.1.f1".into(),
            },
            offset: 5.0,
            text: " world".into(),
        });
        assert!(document.apply(&append_op).changed);
        let turn = document.get_turn("t2").unwrap();
        assert_eq!(frame_text(&turn.steps[0].frames[0]), Some("hello world"));

        let marker_frame = TranscriptFrame::Notice(NoticeFrame {
            kind: "notice",
            frame_id: "t2.1.f2".into(),
            level: NoticeFrameLevel::Info,
            source: None,
            message: "hi".into(),
            detail: None,
        });
        let marker_frame_op = TranscriptOperation::FrameUpsert(FrameUpsertOp {
            op: "frame.upsert",
            turn_id: "t2".into(),
            step_id: "t2.1".into(),
            frame: marker_frame,
        });
        assert!(document.apply(&marker_frame_op).changed);
        let gap = document
            .apply(&TranscriptOperation::Append(AppendOp {
                op: "append",
                target: AppendTarget::Frame {
                    turn_id: "t2".into(),
                    step_id: "t2.1".into(),
                    frame_id: "t2.1.f2".into(),
                },
                offset: 0.0,
                text: "x".into(),
            }))
            .gap
            .unwrap();
        assert_eq!(gap.expected, 0.0);
    }

    #[core::prelude::v1::test]
    fn remove_items_drops_linked_pending_interactions_and_window_snapshot() {
        let turn = TranscriptTurn {
            kind: "turn",
            turn_id: "t1".into(),
            trigger_prompt_id: None,
            ordinal: 1.0,
            state: TurnState::Running,
            origin: TurnOrigin::Other { payload: None },
            prompt: None,
            attachment_ids: None,
            steps: vec![TranscriptStep {
                kind: "step",
                step_id: "t1.1".into(),
                turn_id: "t1".into(),
                ordinal: 1.0,
                state: StepState::Running,
                frames: vec![TranscriptFrame::Tool(ToolCallFrame {
                    kind: "tool",
                    frame_id: "t1.1.f1".into(),
                    tool_call_id: "call1".into(),
                    name: "read".into(),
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
                })],
                started_at: None,
                ended_at: None,
                usage: None,
                finish_reason: None,
                llm_timing: None,
                retry: None,
                end_reason: None,
                end_message: None,
            }],
            started_at: None,
            ended_at: None,
            usage: None,
            duration_ms: None,
            error: None,
            wedged: None,
        };
        let interaction = TranscriptInteraction {
            interaction_id: "i1".into(),
            interaction_kind: crate::packages::transcript::src::model::interaction::InteractionKind::Approval,
            tool_call_id: Some("call1".into()),
            state: InteractionState::Pending,
            request: None,
            response: None,
        };
        let mut document = TranscriptDocument::new(Some(TranscriptDocumentInit {
            items: vec![TranscriptItem::Turn(turn)],
            interactions: vec![interaction],
            pending_interactions: Some(vec!["i1".into()]),
            ..Default::default()
        }));
        let removed = document.apply(&TranscriptOperation::ItemsRemove(
            crate::packages::transcript::src::ops::operation::ItemsRemoveOp {
                op: "items.remove",
                ids: vec!["t1".into()],
            },
        ));
        assert!(removed.changed);
        assert!(document.items().is_empty());
        assert!(document.interactions().is_empty());
        assert!(document.pending_interactions().is_empty());

        let mut windowed = TranscriptDocument::new(None);
        for id in ["t1", "t2", "t3"] {
            windowed.apply(&TranscriptOperation::TurnUpsert(TurnUpsertOp {
                op: "turn.upsert",
                turn: header(id, id[1..].parse().unwrap()),
            }));
            windowed.apply(&TranscriptOperation::MarkerUpsert(MarkerUpsertOp {
                op: "marker.upsert",
                item: TranscriptMarker {
                    kind: "marker",
                    marker_id: format!("m-{id}"),
                    marker: "undo".into(),
                    payload: None,
                    at: None,
                },
                before_turn: None,
            }));
        }
        let snapshot = windowed.snapshot(Some(SnapshotWindow { tail_turns: 1.0 }));
        assert_eq!(snapshot.has_more_older, Some(true));
        assert_eq!(snapshot.items.len(), 2);
        assert_eq!(item_id(&snapshot.items[0]), "t3");
        assert_eq!(item_id(&snapshot.items[1]), "m-t3");
    }
}