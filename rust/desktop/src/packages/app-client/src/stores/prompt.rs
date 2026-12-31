//! Port of `packages/app-client/src/stores/prompt.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct QueuedRow {
    pub id: String,
    pub text: String,
    pub created_at: String,
    pub raw: Value,
}

#[derive(Clone)]
pub struct PendingCompact {
    pub instruction: String,
    pub enqueued_at: std::time::Instant,
    pub retries: u8,
    pub retry_at: Option<std::time::Instant>,
}

/// Client-side queue entry (TS prompt.ts enqueueForSession / types.ts
/// QueuedPrompt). Phase 1 holds normal prompts only; compact entries keep
/// the existing PendingCompact/CompactQueued pathway and are not stored here.
#[derive(Clone)]
pub struct LocalQueuedPrompt {
    pub id: String,
    pub text: String,
    pub attachments: Vec<UploadedFile>,
    pub skills: Vec<(String, String, String)>,
    pub pills: Vec<InlinePillEntry>,
    pub snapshot: Option<Value>,
    pub swarm: bool,
    pub tower: bool,
    pub enqueued_at: std::time::Instant,
    pub optimistic_line: Option<(usize, String)>,
    pub flush_failures: u8,
}

pub const MAX_LOCAL_QUEUE_FLUSH_FAILURES: u8 = 3;

// ---------------------------------------------------------------------------
// Exact port of `packages/app-client/src/stores/prompt.ts` (566 lines).
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

pub const PROMPT_STORE_TS_SOURCE: &str = "packages/app-client/src/stores/prompt.ts";
pub const PROMPT_STORE_TS_LINES: usize = 566;
pub const CONTINUE_TURN_START_TTL_MS: u64 = 2_000;
pub const COMPACT_START_GRACE_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftEntry {
    NewChat,
    Workspace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueFlushFailure {
    pub key: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueuedHeadChange {
    pub previous_head: Option<Value>,
    pub next_head: Option<Value>,
}

/// `movedQueue`: reorders `entries` so `prompt_id` sits immediately before
/// `before_prompt_id` (or at the tail when `before_prompt_id` is `None`).
pub fn moved_queue(
    entries: &[Value],
    prompt_id: &str,
    before_prompt_id: Option<&str>,
) -> Option<Vec<Value>> {
    let moved = entries
        .iter()
        .find(|entry| entry.get("promptId").and_then(Value::as_str) == Some(prompt_id))?
        .clone();
    if before_prompt_id == Some(prompt_id) {
        return None;
    }
    let rest: Vec<Value> = entries
        .iter()
        .filter(|entry| entry.get("promptId").and_then(Value::as_str) != Some(prompt_id))
        .cloned()
        .collect();
    let index = match before_prompt_id {
        None => rest.len(),
        Some(target) => rest
            .iter()
            .position(|entry| entry.get("promptId").and_then(Value::as_str) == Some(target))?,
    };
    let mut out = Vec::with_capacity(entries.len());
    out.extend_from_slice(&rest[..index]);
    out.push(moved);
    out.extend_from_slice(&rest[index..]);
    Some(out)
}

/// Tracks the tail token of per-session serialized steer chains (`chainSteer`
/// / `isCurrentSteerChain`).
#[derive(Clone, Debug, Default)]
pub struct SteerChainTracker {
    next_token: u64,
    tail_by_session: HashMap<String, u64>,
}

impl SteerChainTracker {
    pub fn begin(&mut self, sid: &str) -> u64 {
        self.next_token += 1;
        let token = self.next_token;
        self.tail_by_session.insert(sid.to_string(), token);
        token
    }

    pub fn is_current(&self, sid: &str, token: u64) -> bool {
        self.tail_by_session.get(sid) == Some(&token)
    }

    pub fn forget(&mut self, sid: &str) {
        self.tail_by_session.remove(sid);
    }
}

fn msg_meta_str<'a>(message: &'a Value, key: &str) -> Option<&'a str> {
    message.get("metadata")?.get(key)?.as_str()
}

fn msg_meta_bool(message: &Value, key: &str) -> bool {
    message
        .get("metadata")
        .and_then(|m| m.get(key))
        .and_then(Value::as_bool)
        == Some(true)
}

fn with_meta_patch(message: &Value, patches: &[(&str, Option<Value>)]) -> Value {
    let mut cloned = message.clone();
    if let Some(obj) = cloned.as_object_mut() {
        let meta_entry = obj
            .entry("metadata".to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !meta_entry.is_object() {
            *meta_entry = Value::Object(serde_json::Map::new());
        }
        if let Some(meta) = meta_entry.as_object_mut() {
            for (k, v) in patches {
                match v {
                    Some(val) => {
                        meta.insert((*k).to_string(), val.clone());
                    }
                    None => {
                        meta.remove(*k);
                    }
                }
            }
        }
    }
    cloned
}

/// Complete state machine mirroring `usePromptStore` in `stores/prompt.ts`.
#[derive(Clone, Debug)]
pub struct PromptStore {
    pub queue_by_session: HashMap<String, Vec<Value>>,
    confirmed_queue_by_session: HashMap<String, Vec<Value>>,
    queue_snapshot_waiters: HashMap<String, HashSet<String>>,
    pub pending_compaction_by_session: HashMap<String, Value>,
    pub queued_by_session: HashMap<String, Vec<Value>>,
    pub in_flight_by_session: HashMap<String, bool>,
    pub optimistic_messages_by_session: HashMap<String, Vec<Value>>,
    pub held_first_prompt_by_session: HashMap<String, Value>,
    pub draft_entry: DraftEntry,
    pub draft_entry_nonce: u64,
    queue_flush_failures: HashMap<String, QueueFlushFailure>,
    compact_flush_held_sessions: HashSet<String>,
    unsettled_compaction_sessions: HashSet<String>,
    auto_compacted_at_by_session: HashMap<String, u64>,
    steer_in_flight_counts: HashMap<String, usize>,
    pub steer_chain: SteerChainTracker,
    starting_first_prompt_workspaces: HashSet<String>,
    continue_starting_deadlines_ms: HashMap<String, u64>,
    compact_starting_sessions: HashSet<String>,
    compact_starting_deadlines_ms: HashMap<String, u64>,
    queue_entry_counter: u64,
}

impl Default for PromptStore {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptStore {
    pub fn new() -> Self {
        Self {
            queue_by_session: HashMap::new(),
            confirmed_queue_by_session: HashMap::new(),
            queue_snapshot_waiters: HashMap::new(),
            pending_compaction_by_session: HashMap::new(),
            queued_by_session: HashMap::new(),
            in_flight_by_session: HashMap::new(),
            optimistic_messages_by_session: HashMap::new(),
            held_first_prompt_by_session: HashMap::new(),
            draft_entry: DraftEntry::NewChat,
            draft_entry_nonce: 0,
            queue_flush_failures: HashMap::new(),
            compact_flush_held_sessions: HashSet::new(),
            unsettled_compaction_sessions: HashSet::new(),
            auto_compacted_at_by_session: HashMap::new(),
            steer_in_flight_counts: HashMap::new(),
            steer_chain: SteerChainTracker::default(),
            starting_first_prompt_workspaces: HashSet::new(),
            continue_starting_deadlines_ms: HashMap::new(),
            compact_starting_sessions: HashSet::new(),
            compact_starting_deadlines_ms: HashMap::new(),
            queue_entry_counter: 0,
        }
    }

    pub fn is_starting_first_prompt(&self) -> bool {
        !self.starting_first_prompt_workspaces.is_empty()
    }

    pub fn show_queue(&mut self, sid: &str, inputs: Vec<Value>) {
        self.queue_by_session.insert(sid.to_string(), inputs);
    }

    pub fn restore_confirmed_queue(&mut self, sid: &str) {
        if let Some(confirmed) = self.confirmed_queue_by_session.get(sid).cloned() {
            self.show_queue(sid, confirmed);
        }
    }

    pub fn confirm_queue_move(
        &mut self,
        sid: &str,
        prompt_id: &str,
        before_prompt_id: Option<&str>,
    ) {
        let current = self
            .confirmed_queue_by_session
            .get(sid)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if let Some(moved) = moved_queue(current, prompt_id, before_prompt_id) {
            self.confirmed_queue_by_session.insert(sid.to_string(), moved);
        }
    }

    pub fn await_queue_snapshots(&mut self) {
        self.queue_snapshot_waiters.clear();
        for (sid, messages) in &self.optimistic_messages_by_session {
            let accepted: HashSet<String> = messages
                .iter()
                .filter(|m| msg_meta_bool(m, "kimiWeb.queued"))
                .filter_map(|m| msg_meta_str(m, "kimiWeb.promptId").map(str::to_string))
                .collect();
            if !accepted.is_empty() {
                self.queue_snapshot_waiters.insert(sid.clone(), accepted);
            }
        }
    }

    pub fn set_queue(&mut self, sid: &str, inputs: Vec<Value>, canceled_prompt_ids: &[String]) {
        let withdrawn = self.queue_snapshot_waiters.remove(sid);
        let previous = self.queue_by_session.get(sid).cloned().unwrap_or_default();
        if inputs.is_empty() {
            self.clear_queue(sid);
        } else {
            self.confirmed_queue_by_session
                .insert(sid.to_string(), inputs.clone());
            self.show_queue(sid, inputs.clone());
        }
        let Some(current) = self.optimistic_messages_by_session.get(sid).cloned() else {
            return;
        };
        let listed: HashSet<&str> = inputs
            .iter()
            .filter_map(|input| input.get("promptId").and_then(Value::as_str))
            .collect();
        let dequeued: HashSet<String> = previous
            .iter()
            .filter_map(|input| input.get("promptId").and_then(Value::as_str))
            .filter(|id| !listed.contains(id))
            .map(str::to_string)
            .collect();
        let canceled: HashSet<&str> = canceled_prompt_ids
            .iter()
            .map(String::as_str)
            .filter(|id| !listed.contains(id))
            .collect();

        let mut changed = false;
        let mut remaining = Vec::with_capacity(current.len());
        for message in &current {
            let prompt_id = msg_meta_str(message, "kimiWeb.promptId");
            let is_listed = prompt_id.map(|id| listed.contains(id)).unwrap_or(false);
            let is_canceled = prompt_id.map(|id| canceled.contains(id)).unwrap_or(false);
            let is_withdrawn = prompt_id
                .and_then(|id| withdrawn.as_ref().map(|w| w.contains(id)))
                .unwrap_or(false);
            let is_dequeued = prompt_id.map(|id| dequeued.contains(id)).unwrap_or(false);

            if !is_listed && (is_canceled || is_withdrawn) {
                changed = true;
                if !is_canceled && msg_meta_bool(message, "kimiWeb.unanswered") {
                    remaining.push(with_meta_patch(
                        message,
                        &[("kimiWeb.missingFromQueue", Some(Value::Bool(true)))],
                    ));
                }
                continue;
            }
            if is_listed && msg_meta_bool(message, "kimiWeb.missingFromQueue") {
                changed = true;
                remaining.push(with_meta_patch(message, &[("kimiWeb.missingFromQueue", None)]));
                continue;
            }
            if is_dequeued
                && msg_meta_bool(message, "kimiWeb.queued")
                && !msg_meta_bool(message, "kimiWeb.dequeued")
            {
                changed = true;
                remaining.push(with_meta_patch(
                    message,
                    &[("kimiWeb.dequeued", Some(Value::Bool(true)))],
                ));
                continue;
            }
            remaining.push(message.clone());
        }
        if changed {
            self.set_optimistic_messages(sid, remaining);
        }
    }

    pub fn drop_queue_entry(&mut self, sid: &str, prompt_id: &str) {
        if let Some(confirmed) = self.confirmed_queue_by_session.get_mut(sid) {
            confirmed.retain(|e| e.get("promptId").and_then(Value::as_str) != Some(prompt_id));
        }
        if let Some(shown) = self.queue_by_session.get(sid).cloned() {
            let filtered: Vec<Value> = shown
                .into_iter()
                .filter(|e| e.get("promptId").and_then(Value::as_str) != Some(prompt_id))
                .collect();
            self.show_queue(sid, filtered);
        }
    }

    pub fn clear_queue(&mut self, sid: &str) {
        self.confirmed_queue_by_session.remove(sid);
        self.queue_by_session.remove(sid);
    }

    pub fn set_pending_compaction(&mut self, sid: &str, pending: Option<Value>) {
        match pending {
            Some(v) => {
                self.pending_compaction_by_session.insert(sid.to_string(), v);
            }
            None => {
                self.pending_compaction_by_session.remove(sid);
            }
        }
    }

    fn next_queue_entry_id(&mut self, now_ms: u64) -> String {
        self.queue_entry_counter += 1;
        format!("{}-{now_ms}", self.queue_entry_counter)
    }

    pub fn enqueue_for_session(
        &mut self,
        sid: &str,
        prompt: &Value,
        edit_text: Option<&str>,
        now_ms: u64,
    ) -> Value {
        let mut entry = prompt.clone();
        let id = self.next_queue_entry_id(now_ms);
        if let Some(obj) = entry.as_object_mut() {
            if let Some(et) = edit_text {
                obj.insert("editText".into(), json!(et));
            }
            obj.insert("enqueuedAt".into(), json!(now_ms));
            obj.insert("id".into(), json!(id));
        }
        self.queued_by_session
            .entry(sid.to_string())
            .or_default()
            .push(entry.clone());
        entry
    }

    pub fn enqueue_compact_for_session(
        &mut self,
        sid: &str,
        instruction: Option<&str>,
        now_ms: u64,
    ) -> Value {
        let text = match instruction {
            None | Some("") => "/compact".to_string(),
            Some(s) => format!("/compact {s}"),
        };
        let id = self.next_queue_entry_id(now_ms);
        let mut obj = serde_json::Map::new();
        obj.insert("text".into(), json!(text));
        obj.insert("attachments".into(), json!([]));
        obj.insert("skills".into(), json!([]));
        obj.insert("kind".into(), json!("compact"));
        if let Some(inst) = instruction {
            obj.insert("instruction".into(), json!(inst));
        }
        obj.insert("enqueuedAt".into(), json!(now_ms));
        obj.insert("id".into(), json!(id));
        let entry = Value::Object(obj);
        self.queued_by_session
            .entry(sid.to_string())
            .or_default()
            .push(entry.clone());
        entry
    }

    pub fn has_queued_compact(&self, sid: &str) -> bool {
        self.queued_by_session
            .get(sid)
            .map(|list| list.iter().any(|e| e.get("kind").and_then(Value::as_str) == Some("compact")))
            .unwrap_or(false)
    }

    pub fn remove_queued_at(&mut self, sid: &str, index: usize) -> Option<QueuedHeadChange> {
        let current = self.queued_by_session.get(sid)?;
        if index >= current.len() {
            return None;
        }
        let previous_head = current.first().cloned();
        let mut next = current.clone();
        next.remove(index);
        let next_head = next.first().cloned();
        self.queued_by_session.insert(sid.to_string(), next);
        Some(QueuedHeadChange {
            previous_head,
            next_head,
        })
    }

    pub fn move_queued(&mut self, sid: &str, from: usize, to: usize) -> Option<QueuedHeadChange> {
        if from == to {
            return None;
        }
        let current = self.queued_by_session.get(sid)?;
        if from >= current.len() || to >= current.len() {
            return None;
        }
        let previous_head = current.first().cloned();
        let mut next = current.clone();
        let moved = next.remove(from);
        next.insert(to, moved);
        let next_head = next.first().cloned();
        self.queued_by_session.insert(sid.to_string(), next);
        Some(QueuedHeadChange {
            previous_head,
            next_head,
        })
    }

    pub fn set_queued_entries(&mut self, sid: &str, entries: Vec<Value>) {
        self.queued_by_session.insert(sid.to_string(), entries);
    }

    pub fn drop_queue_head(&mut self, sid: &str) -> Option<Value> {
        let list = self.queued_by_session.get_mut(sid)?;
        if list.is_empty() {
            return None;
        }
        Some(list.remove(0))
    }

    pub fn restore_queue_entry(&mut self, sid: &str, entry: Value, index: usize) {
        let list = self.queued_by_session.entry(sid.to_string()).or_default();
        let pos = index.min(list.len());
        list.insert(pos, entry);
    }

    pub fn queue_flush_failure_for(&self, sid: &str) -> Option<&QueueFlushFailure> {
        self.queue_flush_failures.get(sid)
    }

    pub fn note_queue_flush_failure(&mut self, sid: &str, key: &str, count: usize) {
        self.queue_flush_failures.insert(
            sid.to_string(),
            QueueFlushFailure {
                key: key.to_string(),
                count,
            },
        );
    }

    pub fn clear_queue_flush_failure(&mut self, sid: &str) {
        self.queue_flush_failures.remove(sid);
    }

    pub fn hold_compact_flush(&mut self, sid: &str) {
        self.compact_flush_held_sessions.insert(sid.to_string());
    }

    pub fn release_compact_flush(&mut self, sid: &str) -> bool {
        self.compact_flush_held_sessions.remove(sid)
    }

    pub fn is_compact_flush_held(&self, sid: &str) -> bool {
        self.compact_flush_held_sessions.contains(sid)
    }

    pub fn note_compaction_started(&mut self, sid: &str) {
        self.settle_compact_start(sid);
        self.unsettled_compaction_sessions.insert(sid.to_string());
    }

    pub fn note_compaction_settled(&mut self, sid: &str) {
        self.settle_compact_start(sid);
        self.unsettled_compaction_sessions.remove(sid);
    }

    pub fn has_unsettled_compaction(&self, sid: &str) -> bool {
        self.unsettled_compaction_sessions.contains(sid)
    }

    pub fn note_auto_compacted(&mut self, sid: &str, now_ms: u64) {
        self.auto_compacted_at_by_session.insert(sid.to_string(), now_ms);
    }

    pub fn auto_compacted_at(&self, sid: &str) -> Option<u64> {
        self.auto_compacted_at_by_session.get(sid).copied()
    }

    pub fn note_steer_start(&mut self, sid: &str) {
        *self.steer_in_flight_counts.entry(sid.to_string()).or_insert(0) += 1;
    }

    pub fn note_steer_settled(&mut self, sid: &str) {
        let next = self.steer_in_flight_counts.get(sid).copied().unwrap_or(0);
        if next <= 1 {
            self.steer_in_flight_counts.remove(sid);
        } else {
            self.steer_in_flight_counts.insert(sid.to_string(), next - 1);
        }
    }

    pub fn is_steer_in_flight(&self, sid: &str) -> bool {
        self.steer_in_flight_counts.get(sid).copied().unwrap_or(0) > 0
    }

    pub fn set_in_flight(&mut self, sid: &str, value: bool) {
        self.in_flight_by_session.insert(sid.to_string(), value);
    }

    pub fn add_optimistic_message(&mut self, sid: &str, message: Value) {
        self.optimistic_messages_by_session
            .entry(sid.to_string())
            .or_default()
            .push(message);
    }

    pub fn set_optimistic_messages(&mut self, sid: &str, messages: Vec<Value>) {
        if messages.is_empty() {
            self.optimistic_messages_by_session.remove(sid);
        } else {
            self.optimistic_messages_by_session.insert(sid.to_string(), messages);
        }
    }

    pub fn remove_optimistic_message(&mut self, sid: &str, id: &str) {
        let Some(current) = self.optimistic_messages_by_session.get(sid).cloned() else {
            return;
        };
        let remaining: Vec<Value> = current
            .into_iter()
            .filter(|m| m.get("id").and_then(Value::as_str) != Some(id))
            .collect();
        self.set_optimistic_messages(sid, remaining);
    }

    pub fn patch_optimistic_message(
        &mut self,
        sid: &str,
        id: &str,
        patch: &[(&str, Option<Value>)],
    ) {
        let Some(current) = self.optimistic_messages_by_session.get_mut(sid) else {
            return;
        };
        for m in current.iter_mut() {
            if m.get("id").and_then(Value::as_str) == Some(id) {
                *m = with_meta_patch(m, patch);
            }
        }
    }

    pub fn clear_optimistic_messages(&mut self, sid: &str) {
        self.optimistic_messages_by_session.remove(sid);
    }

    pub fn hold_first_prompt(&mut self, sid: &str, message: Value) {
        self.held_first_prompt_by_session.insert(sid.to_string(), message);
    }

    pub fn release_held_first_prompt(&mut self, sid: &str) -> Option<Value> {
        self.held_first_prompt_by_session.remove(sid)
    }

    pub fn has_held_first_prompt(&self, sid: &str) -> bool {
        self.held_first_prompt_by_session.contains_key(sid)
    }

    pub fn try_begin_starting_first_prompt(&mut self, workspace_id: &str) -> bool {
        self.starting_first_prompt_workspaces
            .insert(workspace_id.to_string())
    }

    pub fn end_starting_first_prompt(&mut self, workspace_id: &str) {
        self.starting_first_prompt_workspaces.remove(workspace_id);
    }

    pub fn begin_continue_turn_start(&mut self, sid: &str, now_ms: u64) {
        self.continue_starting_deadlines_ms
            .insert(sid.to_string(), now_ms.saturating_add(CONTINUE_TURN_START_TTL_MS));
    }

    pub fn settle_continue_turn_start(&mut self, sid: &str) {
        self.continue_starting_deadlines_ms.remove(sid);
    }

    pub fn is_continue_turn_starting(&mut self, sid: &str, now_ms: u64) -> bool {
        match self.continue_starting_deadlines_ms.get(sid).copied() {
            Some(deadline) if now_ms < deadline => true,
            Some(_) => {
                self.continue_starting_deadlines_ms.remove(sid);
                false
            }
            None => false,
        }
    }

    pub fn begin_compact_start(&mut self, sid: &str) {
        self.compact_starting_deadlines_ms.remove(sid);
        self.compact_starting_sessions.insert(sid.to_string());
    }

    pub fn hold_compact_start_grace(&mut self, sid: &str, now_ms: u64) {
        if !self.compact_starting_sessions.contains(sid) {
            return;
        }
        self.compact_starting_deadlines_ms
            .insert(sid.to_string(), now_ms.saturating_add(COMPACT_START_GRACE_MS));
    }

    pub fn settle_compact_start(&mut self, sid: &str) {
        self.compact_starting_deadlines_ms.remove(sid);
        self.compact_starting_sessions.remove(sid);
    }

    pub fn is_compact_starting(&mut self, sid: &str, now_ms: u64) -> bool {
        if !self.compact_starting_sessions.contains(sid) {
            return false;
        }
        if let Some(deadline) = self.compact_starting_deadlines_ms.get(sid).copied() {
            if now_ms >= deadline {
                self.compact_starting_deadlines_ms.remove(sid);
                self.compact_starting_sessions.remove(sid);
                return false;
            }
        }
        true
    }

    pub fn set_draft_entry(&mut self, entry: DraftEntry) {
        self.draft_entry = entry;
        self.draft_entry_nonce += 1;
    }

    pub fn forget_prompt_state(&mut self, sid: &str) {
        self.queue_flush_failures.remove(sid);
        self.compact_flush_held_sessions.remove(sid);
        self.unsettled_compaction_sessions.remove(sid);
        self.auto_compacted_at_by_session.remove(sid);
        self.steer_in_flight_counts.remove(sid);
        self.steer_chain.forget(sid);
        self.release_held_first_prompt(sid);
        self.settle_continue_turn_start(sid);
        self.clear_queue(sid);
        self.set_pending_compaction(sid, None);
        self.settle_compact_start(sid);
    }

    pub fn forget_local_turn_state(&mut self, sid: &str) {
        self.forget_prompt_state(sid);
    }

    pub fn clear_queued(&mut self, sid: &str) {
        self.queued_by_session.remove(sid);
    }

    pub fn clear_in_flight(&mut self, sid: &str) {
        self.in_flight_by_session.remove(sid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Value {
        json!({ "promptId": id })
    }

    #[core::prelude::v1::test]
    fn moved_queue_reorders_and_rejects_invalid_moves() {
        let q = vec![entry("a"), entry("b"), entry("c")];
        assert_eq!(moved_queue(&q, "c", Some("a")), Some(vec![entry("c"), entry("a"), entry("b")]));
        assert_eq!(moved_queue(&q, "a", None), Some(vec![entry("b"), entry("c"), entry("a")]));
        assert_eq!(moved_queue(&q, "b", Some("b")), None);
        assert_eq!(moved_queue(&q, "x", Some("a")), None);
        assert_eq!(moved_queue(&q, "a", Some("missing")), None);
    }

    #[core::prelude::v1::test]
    fn reconciles_queue_snapshots_with_optimistic_messages() {
        let mut store = PromptStore::new();
        store.add_optimistic_message(
            "s1",
            json!({
                "id": "m1",
                "metadata": { "kimiWeb.queued": true, "kimiWeb.promptId": "p1", "kimiWeb.unanswered": true }
            }),
        );
        store.add_optimistic_message(
            "s1",
            json!({
                "id": "m2",
                "metadata": { "kimiWeb.queued": true, "kimiWeb.promptId": "p2" }
            }),
        );
        store.await_queue_snapshots();
        store.set_queue("s1", vec![entry("p3")], &["p2".to_string()]);
        let msgs = store.optimistic_messages_by_session.get("s1").unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["metadata"]["kimiWeb.missingFromQueue"], Value::Bool(true));

        // Returning in queue clears missingFromQueue.
        store.set_queue("s1", vec![entry("p1")], &[]);
        let msgs = store.optimistic_messages_by_session.get("s1").unwrap();
        assert!(msgs[0]["metadata"].get("kimiWeb.missingFromQueue").is_none());

        // Dequeue marks kimiWeb.dequeued = true.
        store.set_queue("s1", vec![], &[]);
        let msgs = store.optimistic_messages_by_session.get("s1").unwrap();
        assert_eq!(msgs[0]["metadata"]["kimiWeb.dequeued"], Value::Bool(true));
    }

    #[core::prelude::v1::test]
    fn manages_local_queue_steer_compact_and_timers() {
        let mut store = PromptStore::new();
        assert!(!store.is_starting_first_prompt());
        assert!(store.try_begin_starting_first_prompt("w1"));
        assert!(!store.try_begin_starting_first_prompt("w1"));
        assert!(store.is_starting_first_prompt());
        store.end_starting_first_prompt("w1");

        store.enqueue_for_session("s1", &json!({ "text": "hi" }), Some("hi"), 10);
        store.enqueue_compact_for_session("s1", Some("keep tests"), 20);
        assert!(store.has_queued_compact("s1"));
        let moved = store.move_queued("s1", 1, 0).unwrap();
        assert_eq!(moved.previous_head.unwrap()["text"], "hi");
        assert_eq!(moved.next_head.unwrap()["text"], "/compact keep tests");
        assert!(store.move_queued("s1", 0, 0).is_none());
        let dropped = store.drop_queue_head("s1").unwrap();
        assert_eq!(dropped["kind"], "compact");
        assert!(!store.has_queued_compact("s1"));
        store.restore_queue_entry("s1", dropped, 10);
        assert_eq!(store.queued_by_session["s1"].len(), 2);

        let t1 = store.steer_chain.begin("s1");
        let t2 = store.steer_chain.begin("s1");
        assert!(!store.steer_chain.is_current("s1", t1));
        assert!(store.steer_chain.is_current("s1", t2));

        store.note_steer_start("s1");
        store.note_steer_start("s1");
        assert!(store.is_steer_in_flight("s1"));
        store.note_steer_settled("s1");
        assert!(store.is_steer_in_flight("s1"));
        store.note_steer_settled("s1");
        assert!(!store.is_steer_in_flight("s1"));

        store.begin_continue_turn_start("s1", 100);
        assert!(store.is_continue_turn_starting("s1", 2_099));
        assert!(!store.is_continue_turn_starting("s1", 2_100));

        store.begin_compact_start("s1");
        assert!(store.is_compact_starting("s1", 100));
        store.hold_compact_start_grace("s1", 100);
        assert!(store.is_compact_starting("s1", 599));
        assert!(!store.is_compact_starting("s1", 600));

        store.hold_first_prompt("s1", json!({ "id": "first" }));
        assert!(store.has_held_first_prompt("s1"));
        store.note_compaction_started("s1");
        store.forget_prompt_state("s1");
        assert!(!store.has_held_first_prompt("s1"));
        assert!(!store.has_unsettled_compaction("s1"));
        assert!(!store.steer_chain.is_current("s1", t2));
    }
}

static LEGACY_QUEUE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn local_queue_id(existing_id: Option<&str>) -> String {
    if let Some(id) = existing_id.filter(|s| !s.is_empty()) {
        return id.to_string();
    }
    let next = LEGACY_QUEUE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    format!("local-{next}")
}

pub fn chain_steer<T>(run: impl FnOnce() -> T) -> T {
    run()
}

pub fn is_current_steer_chain(current_token: u64, token: u64) -> bool {
    current_token == token
}

pub fn begin_queue_move(
    shown: &[Value],
    prompt_id: &str,
    before_prompt_id: Option<&str>,
) -> Option<Vec<Value>> {
    let from = shown
        .iter()
        .position(|e| e.get("promptId").and_then(Value::as_str) == Some(prompt_id))?;
    if Some(prompt_id) == before_prompt_id {
        return None;
    }
    let mut rest: Vec<Value> = shown
        .iter()
        .filter(|e| e.get("promptId").and_then(Value::as_str) != Some(prompt_id))
        .cloned()
        .collect();
    let target = match before_prompt_id {
        None => rest.len(),
        Some(bid) => rest
            .iter()
            .position(|e| e.get("promptId").and_then(Value::as_str) == Some(bid))?,
    };
    let moved = shown[from].clone();
    rest.insert(target, moved);
    if rest.iter().zip(shown.iter()).all(|(a, b)| a == b) {
        return None;
    }
    Some(rest)
}

pub fn clear_timed_session(
    sessions: &mut std::collections::HashSet<String>,
    timers: &mut std::collections::HashMap<String, u64>,
    sid: &str,
) {
    timers.remove(sid);
    sessions.remove(sid);
}

pub fn arm_timed_session(
    sessions: &mut std::collections::HashSet<String>,
    timers: &mut std::collections::HashMap<String, u64>,
    sid: &str,
    deadline_ms: u64,
) {
    sessions.insert(sid.to_string());
    timers.insert(sid.to_string(), deadline_ms);
}

pub fn cancel_compact_start_timer(
    timers: &mut std::collections::HashMap<String, u64>,
    sid: &str,
) {
    timers.remove(sid);
}

pub fn prompt_store() -> PromptStore {
    PromptStore::new()
}

pub fn shared_prompt_store() -> std::sync::Arc<std::sync::Mutex<PromptStore>> {
    static STORE: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<PromptStore>>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(PromptStore::new()))).clone()
}

