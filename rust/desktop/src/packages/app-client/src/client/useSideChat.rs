//! Port of `packages/app-client/src/client/useSideChat.ts`.
//!
//! The TS composable owns side-chat targets, pending messages and close
//! requests. Rust keeps the bookkeeping: target lists and sequences, parent
//! lookup, pending-message pruning, the submitting counter, draft semantics and
//! pending-close persistence.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/client/useSideChat.ts";
pub const TS_LINES: usize = 691;

pub const TS_FUNCTIONS: &[&str] = &["useSideChat"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SideChatTarget", "interface"),
    ("SideChatOpenResult", "interface"),
    ("UseSideChatDeps", "interface"),
    ("useSideChat", "function"),
];

pub const PENDING_SIDE_CHAT_CLOSES_STORAGE_KEY: &str = "kimi-web.side-chat.pending-closes.v1";

/// `sideAgentKey`: `sessionId\0agentId`.
pub fn side_agent_key(session_id: &str, agent_id: &str) -> String {
    format!("{session_id}\u{0}{agent_id}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideChatTarget {
    pub agentId: String,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingClose {
    pub sessionId: String,
    pub agentId: String,
}

/// `loadPersistedPendingCloses`: only entries with string session/agent ids
/// survive; malformed JSON yields an empty list.
pub fn load_persisted_pending_closes(raw: Option<&str>) -> Vec<PendingClose> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let record = item.as_object()?;
            let session = record.get("sessionId")?.as_str()?;
            let agent = record.get("agentId")?.as_str()?;
            Some(PendingClose { sessionId: session.to_string(), agentId: agent.to_string() })
        })
        .collect()
}

/// `persistPendingCloseDelta`: merge stored entries, drop removed keys, add
/// upserts, and write the merged list (or remove the key when empty).
pub fn persist_pending_close_delta(
    stored_raw: Option<&str>,
    upserts: &[PendingClose],
    removed_keys: &[String],
) -> Option<String> {
    let mut merged: Vec<(String, PendingClose)> = Vec::new();
    for item in load_persisted_pending_closes(stored_raw) {
        let key = side_agent_key(&item.sessionId, &item.agentId);
        merged.retain(|(existing, _)| existing != &key);
        merged.push((key, item));
    }
    for key in removed_keys {
        merged.retain(|(existing, _)| existing != key);
    }
    for item in upserts {
        let key = side_agent_key(&item.sessionId, &item.agentId);
        merged.retain(|(existing, _)| existing != &key);
        merged.push((key, item.clone()));
    }
    if merged.is_empty() {
        return None;
    }
    let list: Vec<Value> = merged
        .into_iter()
        .map(|(_, item)| serde_json::json!({ "sessionId": item.sessionId, "agentId": item.agentId }))
        .collect();
    Some(Value::Array(list).to_string())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideChatTargets {
    targetsBySession: std::collections::BTreeMap<String, Vec<SideChatTarget>>,
    seqBySession: std::collections::BTreeMap<String, u64>,
    closedKeys: std::collections::BTreeSet<String>,
}

impl SideChatTargets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn of_session(&self, session_id: &str) -> Vec<SideChatTarget> {
        self.targetsBySession.get(session_id).cloned().unwrap_or_default()
    }

    pub fn has(&self, session_id: &str, agent_id: &str) -> bool {
        self.of_session(session_id).iter().any(|target| target.agentId == agent_id)
    }

    /// Adds a target, keeping the session sequence at the maximum seen.
    pub fn add(&mut self, session_id: &str, target: SideChatTarget) {
        let seq = self.seqBySession.get(session_id).copied().unwrap_or(0);
        self.seqBySession.insert(session_id.to_string(), seq.max(target.seq));
        self.targetsBySession.entry(session_id.to_string()).or_default().push(target);
    }

    /// Restores a target unless it is closed or already present.
    pub fn restore(&mut self, session_id: &str, target: SideChatTarget) {
        if self.is_closed(session_id, &target.agentId) || self.has(session_id, &target.agentId) {
            return;
        }
        self.add(session_id, target);
    }

    /// Active session first, then sessions in reverse insertion order.
    pub fn parent_of(&self, agent_id: &str, active_session: Option<&str>) -> Option<String> {
        if let Some(active) = active_session {
            if self.has(active, agent_id) {
                return Some(active.to_string());
            }
        }
        self.targetsBySession
            .iter()
            .rev()
            .find(|(_, targets)| targets.iter().any(|target| target.agentId == agent_id))
            .map(|(session_id, _)| session_id.clone())
    }

    pub fn is_closed(&self, session_id: &str, agent_id: &str) -> bool {
        self.closedKeys.contains(&side_agent_key(session_id, agent_id))
    }

    pub fn mark_closed(&mut self, session_id: &str, agent_id: &str) {
        self.closedKeys.insert(side_agent_key(session_id, agent_id));
    }

    pub fn unmark_closed(&mut self, session_id: &str, agent_id: &str) {
        self.closedKeys.remove(&side_agent_key(session_id, agent_id));
    }

    /// The last target of a session is the active side chat.
    pub fn active_of(&self, session_id: &str) -> Option<SideChatTarget> {
        self.of_session(session_id).last().cloned()
    }

    pub fn sequence(&self, session_id: &str) -> u64 {
        self.seqBySession.get(session_id).copied().unwrap_or(0)
    }
}

/// Which prompt ids are still unacknowledged: a pending message is kept when it
/// has no prompt id or that id is not in the projected turns.
pub fn prune_echoed_messages(pending: &[Value], turn_prompt_ids: &[String]) -> Vec<Value> {
    pending
        .iter()
        .filter(|message| {
            let prompt_id = message.get("promptId").and_then(Value::as_str);
            match prompt_id {
                None => true,
                Some(id) => !turn_prompt_ids.iter().any(|existing| existing == id),
            }
        })
        .cloned()
        .collect()
}

/// `adjustSubmitting`: a per-agent counter that is removed at zero.
pub fn adjust_submitting(current: u64, delta: i64) -> Option<u64> {
    let next = current as i64 + delta;
    if next > 0 {
        Some(next as u64)
    } else {
        None
    }
}

/// `saveSideChatDraft`: an empty text removes the stored draft.
pub fn save_side_chat_draft(drafts: &mut std::collections::BTreeMap<String, String>, session_id: &str, text: &str) {
    if !text.is_empty() {
        drafts.insert(session_id.to_string(), text.to_string());
        return;
    }
    drafts.remove(session_id);
}

/// `sideChatDraft`: missing drafts read as an empty string.
pub fn side_chat_draft(drafts: &std::collections::BTreeMap<String, String>, session_id: &str) -> String {
    drafts.get(session_id).cloned().unwrap_or_default()
}

/// `clearSideChatDraftIfUnchanged`: only clear when the live draft equals the
/// snapshot that was sent.
pub fn clear_side_chat_draft_if_unchanged(
    drafts: &mut std::collections::BTreeMap<String, String>,
    session_id: &str,
    snapshot: &str,
) -> bool {
    if drafts.get(session_id).map(String::as_str) != Some(snapshot) {
        return false;
    }
    drafts.remove(session_id);
    true
}

/// `sideChatRunningOf` without the projector: sending, unacknowledged messages
/// or a running agent/last turn all count as running.
pub fn side_chat_running(
    sending: bool,
    unacknowledged: usize,
    has_turns: bool,
    agent_running: bool,
    last_turn_running: bool,
) -> bool {
    if sending || unacknowledged > 0 {
        return true;
    }
    if !has_turns {
        return false;
    }
    agent_running || last_turn_running
}

/// `sideChatTurnErrorOf`: no error while running, otherwise the last turn's.
pub fn side_chat_turn_error(running: bool, last_turn_error: Option<String>) -> Option<String> {
    if running {
        return None;
    }
    last_turn_error
}

/// Bookkeeping state matching `useSideChat.ts`: pending close requests,
/// clear generations, per-agent pending messages, and submitting counters.
#[derive(Clone, Debug, Default)]
pub struct SideChatState {
    pub targets: SideChatTargets,
    pub pending_closes: std::collections::BTreeMap<String, PendingClose>,
    pub clear_generations: std::collections::BTreeMap<String, u64>,
    pub pending_messages: std::collections::BTreeMap<String, Vec<Value>>,
    pub submitting: std::collections::BTreeMap<String, u64>,
    pub drafts: std::collections::BTreeMap<String, String>,
}

impl SideChatState {
    pub fn add_pending_close(&mut self, session_id: &str, agent_id: &str) {
        let key = side_agent_key(session_id, agent_id);
        self.pending_closes.insert(
            key,
            PendingClose { sessionId: session_id.to_string(), agentId: agent_id.to_string() },
        );
        self.targets.mark_closed(session_id, agent_id);
    }

    pub fn remove_pending_closes(&mut self, keys: &[String]) -> Vec<String> {
        let mut removed = Vec::new();
        for key in keys {
            if self.pending_closes.remove(key).is_some() {
                removed.push(key.clone());
            }
        }
        removed
    }

    pub fn clear_generation(&self, session_id: &str) -> u64 {
        self.clear_generations.get(session_id).copied().unwrap_or(0)
    }

    pub fn bump_clear_generation(&mut self, session_id: &str) -> u64 {
        let next = self.clear_generation(session_id) + 1;
        self.clear_generations.insert(session_id.to_string(), next);
        next
    }

    pub fn set_pending_messages(&mut self, session_id: &str, agent_id: &str, messages: Vec<Value>) {
        if !self.targets.has(session_id, agent_id) {
            return;
        }
        self.pending_messages.insert(side_agent_key(session_id, agent_id), messages);
    }

    pub fn unacknowledged_messages_of(&self, session_id: &str, agent_id: &str) -> Vec<Value> {
        self.pending_messages
            .get(&side_agent_key(session_id, agent_id))
            .cloned()
            .unwrap_or_default()
    }

    pub fn side_chat_sending_of(&self, session_id: &str, agent_id: &str) -> bool {
        self.submitting.get(&side_agent_key(session_id, agent_id)).copied().unwrap_or(0) > 0
    }

    pub fn adjust_submitting_for(&mut self, session_id: &str, agent_id: &str, delta: i64) {
        let key = side_agent_key(session_id, agent_id);
        let current = self.submitting.get(&key).copied().unwrap_or(0);
        match adjust_submitting(current, delta) {
            Some(next) => {
                self.submitting.insert(key, next);
            }
            None => {
                self.submitting.remove(&key);
            }
        }
    }

    pub fn clear_side_chat_for_session(&mut self, session_id: &str) {
        let agents: Vec<String> = self
            .targets
            .of_session(session_id)
            .into_iter()
            .map(|t| t.agentId)
            .collect();
        for agent_id in agents {
            let key = side_agent_key(session_id, &agent_id);
            self.pending_messages.remove(&key);
            self.submitting.remove(&key);
        }
        self.targets.targetsBySession.remove(session_id);
        self.drafts.remove(session_id);
        self.bump_clear_generation(session_id);
    }
}

pub fn refused_while_worktree_held(holds_prompts: bool, blocks_send: bool) -> bool {
    holds_prompts || blocks_send
}

impl SideChatState {
    pub fn side_chat_targets_of_session(&self, session_id: &str) -> Vec<SideChatTarget> {
        self.targets.of_session(session_id)
    }

    pub fn has_side_chat_target(&self, session_id: &str, agent_id: &str) -> bool {
        self.targets.has(session_id, agent_id)
    }

    pub fn add_side_chat_target(&mut self, session_id: &str, target: SideChatTarget) {
        self.targets.add(session_id, target);
    }

    pub fn restore_side_chat_target(&mut self, session_id: &str, target: SideChatTarget) {
        self.targets.add(session_id, target);
    }

    pub fn side_chat_parent_of(&self, agent_id: &str, active_session: Option<&str>) -> Option<String> {
        self.targets.parent_of(agent_id, active_session)
    }

    pub fn is_closed_side_chat_agent(&self, session_id: &str, agent_id: &str) -> bool {
        let key = side_agent_key(session_id, agent_id);
        !self.targets.has(session_id, agent_id) && !self.pending_messages.contains_key(&key)
    }

    pub fn open_side_chat(
        &mut self,
        session_id: &str,
        create_agent: &mut dyn FnMut(&str) -> Result<SideChatTarget, String>,
    ) -> Result<SideChatTarget, String> {
        let target = create_agent(session_id)?;
        self.add_side_chat_target(session_id, target.clone());
        Ok(target)
    }

    pub fn open_side_chat_on(
        &mut self,
        session_id: &str,
        create_agent: &mut dyn FnMut(&str) -> Result<SideChatTarget, String>,
    ) -> Result<SideChatTarget, String> {
        self.open_side_chat(session_id, create_agent)
    }

    pub fn turns_of<'a>(
        &self,
        session_id: &str,
        agent_id: &str,
        get_turns: &'a dyn Fn(&str, &str) -> &'a [Value],
    ) -> &'a [Value] {
        get_turns(session_id, agent_id)
    }

    pub fn side_chat_turns_of<'a>(
        &self,
        session_id: &str,
        agent_id: &str,
        get_turns: &'a dyn Fn(&str, &str) -> &'a [Value],
    ) -> &'a [Value] {
        self.turns_of(session_id, agent_id, get_turns)
    }

    pub fn side_chat_running_of(&self, session_id: &str, agent_id: &str, running_lookup: &dyn Fn(&str, &str) -> bool) -> bool {
        running_lookup(session_id, agent_id)
    }

    pub fn side_chat_turn_error_of(&self, turns: &[Value]) -> Option<Value> {
        turns
            .last()
            .and_then(|t| t.get("error"))
            .filter(|e| !e.is_null())
            .cloned()
    }

    pub fn clear_close_retry(&mut self, retry_counts: &mut std::collections::HashMap<String, u32>, key: &str) {
        retry_counts.remove(key);
    }

    pub fn evict_side_chat_agent(&mut self, session_id: &str, agent_id: &str, on_closed: &mut dyn FnMut(&str, &str)) {
        let key = side_agent_key(session_id, agent_id);
        self.pending_messages.remove(&key);
        self.submitting.remove(&key);
        on_closed(session_id, agent_id);
    }

    pub fn request_daemon_close(
        &mut self,
        session_id: &str,
        agent_id: &str,
        close_api: &mut dyn FnMut(&str, &str) -> Result<(), Option<i64>>,
        retry_counts: &mut std::collections::HashMap<String, u32>,
    ) -> Option<u64> {
        let key = side_agent_key(session_id, agent_id);
        match close_api(session_id, agent_id) {
            Ok(()) => {
                self.clear_close_retry(retry_counts, &key);
                None
            }
            Err(code) => {
                if matches!(code, Some(40401) | Some(40939)) {
                    self.clear_close_retry(retry_counts, &key);
                    return None;
                }
                let is_server_err = code.is_some_and(|c| c >= 50000 || (500..600).contains(&c));
                if let Some(c) = code {
                    if !is_server_err && c != 401 && c != 429 && c != 40101 {
                        self.clear_close_retry(retry_counts, &key);
                        return None;
                    }
                }
                let attempt = retry_counts.get(&key).copied().unwrap_or(0) + 1;
                retry_counts.insert(key, attempt);
                let shift = (attempt - 1).min(5);
                Some((1_000u64 << shift).min(30_000))
            }
        }
    }

    pub fn flush_pending_closes(
        &mut self,
        pending: &[PendingClose],
        close_api: &mut dyn FnMut(&str, &str) -> Result<(), Option<i64>>,
        retry_counts: &mut std::collections::HashMap<String, u32>,
    ) {
        for item in pending {
            self.targets.mark_closed(&item.sessionId, &item.agentId);
            let _ = self.request_daemon_close(&item.sessionId, &item.agentId, close_api, retry_counts);
        }
    }

    pub fn close_side_chat(
        &mut self,
        agent_id: Option<&str>,
        session_id: Option<&str>,
        active_session_id: Option<&str>,
        close_api: &mut dyn FnMut(&str, &str) -> Result<(), Option<i64>>,
        on_closed: &mut dyn FnMut(&str, &str),
        retry_counts: &mut std::collections::HashMap<String, u32>,
    ) {
        if let Some(aid) = agent_id {
            let parent_id = match session_id {
                Some(sid) if self.has_side_chat_target(sid, aid) => Some(sid.to_string()),
                Some(_) => None,
                None => self.side_chat_parent_of(aid, active_session_id),
            };
            let Some(pid) = parent_id else { return };
            self.evict_side_chat_agent(&pid, aid, on_closed);
            self.targets.mark_closed(&pid, aid);
            let _ = self.request_daemon_close(&pid, aid, close_api, retry_counts);
            if let Some(list) = self.targets.targetsBySession.get_mut(&pid) {
                list.retain(|t| t.agentId != aid);
            }
            return;
        }
        let Some(sid) = active_session_id else { return };
        let targets = self.side_chat_targets_of_session(sid);
        for target in targets {
            self.evict_side_chat_agent(sid, &target.agentId, on_closed);
            self.targets.mark_closed(sid, &target.agentId);
            let _ = self.request_daemon_close(sid, &target.agentId, close_api, retry_counts);
        }
        self.targets.targetsBySession.remove(sid);
    }

    pub fn handle_agent_ended(
        &mut self,
        session_id: &str,
        agent_id: &str,
        retry_counts: &mut std::collections::HashMap<String, u32>,
        on_closed: &mut dyn FnMut(&str, &str),
        destroy_btw_tab: &mut dyn FnMut(&str, &str) -> bool,
    ) {
        let key = side_agent_key(session_id, agent_id);
        self.clear_close_retry(retry_counts, &key);
        if self.has_side_chat_target(session_id, agent_id) {
            self.targets.mark_closed(session_id, agent_id);
            self.evict_side_chat_agent(session_id, agent_id, on_closed);
            if let Some(list) = self.targets.targetsBySession.get_mut(session_id) {
                list.retain(|t| t.agentId != agent_id);
            }
            let _ = destroy_btw_tab(session_id, agent_id);
            return;
        }
        if destroy_btw_tab(session_id, agent_id) {
            self.targets.mark_closed(session_id, agent_id);
            on_closed(session_id, agent_id);
        }
    }

    pub fn send_side_chat_prompt_on(
        &mut self,
        parent: &str,
        agent_id: &str,
        text: &str,
        holds_prompts: bool,
        blocks_send: bool,
        submit: &mut dyn FnMut(&str, &str, &str) -> Result<(), String>,
    ) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() || refused_while_worktree_held(holds_prompts, blocks_send) {
            return false;
        }
        self.adjust_submitting_for(parent, agent_id, 1);
        let ok = submit(parent, agent_id, trimmed).is_ok();
        self.adjust_submitting_for(parent, agent_id, -1);
        ok
    }

    pub fn send_side_chat_prompt(
        &mut self,
        active_session_id: Option<&str>,
        text: &str,
        holds_prompts: bool,
        blocks_send: bool,
        submit: &mut dyn FnMut(&str, &str, &str) -> Result<(), String>,
    ) -> bool {
        let Some(sid) = active_session_id else { return false };
        let Some(target) = self.targets.active_of(sid) else { return false };
        self.send_side_chat_prompt_on(sid, &target.agentId, text, holds_prompts, blocks_send, submit)
    }

    pub fn cancel_side_chat_on(
        &self,
        parent: &str,
        agent_id: &str,
        is_running: bool,
        cancel_api: &mut dyn FnMut(&str, &str) -> Result<bool, String>,
    ) -> bool {
        if parent.is_empty() || agent_id.is_empty() {
            return false;
        }
        if !is_running && !self.side_chat_sending_of(parent, agent_id) {
            return false;
        }
        cancel_api(parent, agent_id).unwrap_or(false)
    }

    pub fn cancel_side_chat(
        &self,
        active_session_id: Option<&str>,
        is_running: bool,
        cancel_api: &mut dyn FnMut(&str, &str) -> Result<bool, String>,
    ) -> bool {
        let Some(sid) = active_session_id else { return false };
        let Some(target) = self.targets.active_of(sid) else { return false };
        self.cancel_side_chat_on(sid, &target.agentId, is_running, cancel_api)
    }
}

pub fn use_side_chat() -> SideChatState {
    SideChatState::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn persists_pending_close_deltas() {
        let stored = json!([{ "sessionId": "s1", "agentId": "a1" }, { "sessionId": "s1", "agentId": "a2" }, { "sessionId": 5 }]).to_string();
        let loaded = load_persisted_pending_closes(Some(&stored));
        assert_eq!(loaded.len(), 2);
        assert!(load_persisted_pending_closes(Some("not json")).is_empty());
        assert!(load_persisted_pending_closes(None).is_empty());
        let removed = vec![side_agent_key("s1", "a1")];
        let next = persist_pending_close_delta(Some(&stored), &[PendingClose { sessionId: "s2".into(), agentId: "b1".into() }], &removed).unwrap();
        let parsed = load_persisted_pending_closes(Some(&next));
        assert_eq!(parsed, vec![
            PendingClose { sessionId: "s1".into(), agentId: "a2".into() },
            PendingClose { sessionId: "s2".into(), agentId: "b1".into() },
        ]);
        // Removing everything removes the storage key.
        let all_removed: Vec<String> = vec![side_agent_key("s1", "a2"), side_agent_key("s2", "b1")];
        assert_eq!(persist_pending_close_delta(Some(&next), &[], &all_removed), None);
    }

    #[core::prelude::v1::test]
    fn tracks_targets_sequences_and_parents() {
        let mut targets = SideChatTargets::new();
        assert!(targets.of_session("s1").is_empty());
        targets.add("s1", SideChatTarget { agentId: "a1".into(), seq: 3 });
        targets.add("s1", SideChatTarget { agentId: "a2".into(), seq: 1 });
        assert_eq!(targets.sequence("s1"), 3);
        assert!(targets.has("s1", "a2"));
        assert_eq!(targets.active_of("s1").unwrap().agentId, "a2");
        assert_eq!(targets.parent_of("a2", Some("s1")), Some("s1".to_string()));
        targets.add("s2", SideChatTarget { agentId: "b1".into(), seq: 1 });
        assert_eq!(targets.parent_of("b1", Some("s1")), Some("s2".to_string()));
        assert_eq!(targets.parent_of("missing", None), None);

        targets.mark_closed("s1", "a1");
        assert!(targets.is_closed("s1", "a1"));
        targets.restore("s1", SideChatTarget { agentId: "a1".into(), seq: 9 });
        assert_eq!(targets.of_session("s1").len(), 2, "closed targets are not restored");
        targets.unmark_closed("s1", "a1");
        targets.restore("s1", SideChatTarget { agentId: "a1".into(), seq: 9 });
        assert_eq!(targets.of_session("s1").len(), 2, "existing targets are not duplicated");
        targets.restore("s1", SideChatTarget { agentId: "a9".into(), seq: 10 });
        assert_eq!(targets.sequence("s1"), 10);
    }

    #[core::prelude::v1::test]
    fn prunes_echoed_messages() {
        let pending = vec![
            json!({ "promptId": "p1", "id": "m1" }),
            json!({ "promptId": "p2", "id": "m2" }),
            json!({ "id": "m3" }),
        ];
        let kept = prune_echoed_messages(&pending, &["p1".to_string()]);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0]["id"], json!("m2"));
        assert_eq!(kept[1]["id"], json!("m3"));
        assert_eq!(prune_echoed_messages(&[], &[]), Vec::<Value>::new());
    }

    #[core::prelude::v1::test]
    fn adjusts_submitting_and_drafts() {
        assert_eq!(adjust_submitting(0, 1), Some(1));
        assert_eq!(adjust_submitting(1, 1), Some(2));
        assert_eq!(adjust_submitting(1, -1), None);
        assert_eq!(adjust_submitting(0, -1), None);

        let mut drafts = std::collections::BTreeMap::new();
        save_side_chat_draft(&mut drafts, "s1", "hello");
        assert_eq!(side_chat_draft(&drafts, "s1"), "hello");
        assert_eq!(side_chat_draft(&drafts, "s2"), "");
        assert!(!clear_side_chat_draft_if_unchanged(&mut drafts, "s1", "other"));
        assert!(clear_side_chat_draft_if_unchanged(&mut drafts, "s1", "hello"));
        assert!(!drafts.contains_key("s1"));
        save_side_chat_draft(&mut drafts, "s1", "x");
        save_side_chat_draft(&mut drafts, "s1", "");
        assert!(!drafts.contains_key("s1"));
    }

    #[core::prelude::v1::test]
    fn derives_running_and_error() {
        assert!(side_chat_running(true, 0, false, false, false));
        assert!(side_chat_running(false, 1, false, false, false));
        assert!(!side_chat_running(false, 0, false, true, true));
        assert!(side_chat_running(false, 0, true, true, false));
        assert!(side_chat_running(false, 0, true, false, true));
        assert!(!side_chat_running(false, 0, true, false, false));
        assert_eq!(side_chat_turn_error(true, Some("boom".into())), None);
        assert_eq!(side_chat_turn_error(false, Some("boom".into())), Some("boom".into()));
        assert_eq!(side_chat_turn_error(false, None), None);
    }

    #[core::prelude::v1::test]
    fn manages_side_chat_pending_closes_generations_and_sending() {
        let mut sc = SideChatState::default();
        sc.targets.add("s1", SideChatTarget { agentId: "a1".into(), seq: 1 });
        sc.set_pending_messages("s1", "a1", vec![json!({"id": "m1"})]);
        sc.set_pending_messages("s1", "unknown", vec![json!({"id": "drop"})]);
        assert_eq!(sc.unacknowledged_messages_of("s1", "a1").len(), 1);
        assert!(sc.unacknowledged_messages_of("s1", "unknown").is_empty());

        sc.adjust_submitting_for("s1", "a1", 1);
        assert!(sc.side_chat_sending_of("s1", "a1"));
        sc.adjust_submitting_for("s1", "a1", -1);
        assert!(!sc.side_chat_sending_of("s1", "a1"));

        sc.add_pending_close("s1", "a1");
        assert!(sc.targets.is_closed("s1", "a1"));
        let removed = sc.remove_pending_closes(&[side_agent_key("s1", "a1")]);
        assert_eq!(removed.len(), 1);

        assert_eq!(sc.clear_generation("s1"), 0);
        sc.clear_side_chat_for_session("s1");
        assert_eq!(sc.clear_generation("s1"), 1);
        assert!(sc.targets.of_session("s1").is_empty());
        assert!(refused_while_worktree_held(true, false));
        assert!(!refused_while_worktree_held(false, false));
    }
}
