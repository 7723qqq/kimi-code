//! Desktop methods ported from client/usePromptPipeline.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn dismiss_occupied(&mut self, p: OccupiedPending) {
        self.is_running = false;
        match &p.retry {
            OccupiedRetry::Undo { .. } => {
                self.occupied_backup = None;
            }
            OccupiedRetry::Compact { .. } => {
                if let Some(b) = self.occupied_backup.take() {
                    if b.text == "/compact" || b.text.starts_with("/compact ") {
                        self.input_refill_pending = Some(b.text);
                    }
                }
            }
            OccupiedRetry::Prompt { .. } | OccupiedRetry::ActivateSkill { .. } => {
                if let Some(b) = self.occupied_backup.take() {
                    if let Some((ix, txt)) = &b.opt_line {
                        if *ix < self.lines.len() && self.lines[*ix].text == *txt {
                            self.lines.remove(*ix);
                        }
                    }
                    if !b.text.is_empty() {
                        self.input_refill_pending = Some(b.text.clone());
                    }
                    if !b.attachments.is_empty() {
                        self.pending_attachments = b.attachments;
                    }
                    if !b.skills.is_empty() {
                        self.pending_skills = b.skills;
                    }
                    if !b.pills.is_empty() {
                        self.pending_inline_pills = b.pills;
                    }
                }
            }
        }
    }

    pub fn main_waitfor_waiting(&self) -> bool {
        let start = self
            .lines
            .iter()
            .rposition(|l| l.kind == 0)
            .map(|i| i + 1)
            .unwrap_or(0);
        self.lines[start..]
            .iter()
            .any(|l| l.tool_name == "WaitFor" && l.tool_status == "running")
    }

    pub fn next_local_queue_entry_id(&mut self) -> String {
        self.local_queue_counter += 1;
        promptId::newPromptId()
    }

    pub fn has_local_queue_for_selected(&self) -> bool {
        self.selected
            .as_ref()
            .and_then(|sid| self.local_queue_by_session.get(sid))
            .is_some_and(|q| !q.is_empty())
    }

    pub fn enqueue_local_prompt(
        &mut self,
        sid: &str,
        text: String,
        attachments: Vec<UploadedFile>,
        skills: Vec<(String, String, String)>,
        pills: Vec<InlinePillEntry>,
        swarm: bool,
        tower: bool,
        optimistic_line: Option<(usize, String)>,
    ) {
        let id = self.next_local_queue_entry_id();
        let optimistic_line = if self.selected.as_deref() == Some(sid)
            && remove_queued_optimistic_line(&mut self.lines, optimistic_line.as_ref()) {
            if let Some(backup) = self.occupied_backup.as_mut() { backup.opt_line = None; }
            None
        } else { optimistic_line };
        let entry = LocalQueuedPrompt {
            id,
            text,
            attachments,
            skills,
            pills,
            snapshot: Some(self.composer_editor.get_snapshot().to_json()),
            swarm,
            tower,
            enqueued_at: std::time::Instant::now(),
            optimistic_line,
            flush_failures: 0,
        };
        self.local_queue_by_session
            .entry(sid.to_string())
            .or_default()
            .push(entry);
    }

    pub fn remove_local_queue_entry(&mut self, sid: &str, entry_id: &str) -> bool {
        let Some(queue) = self.local_queue_by_session.get_mut(sid) else {
            return false;
        };
        let Some(ix) = queue.iter().position(|e| e.id == entry_id) else {
            return false;
        };
        let removed = queue.remove(ix);
        let emptied = queue.is_empty();
        if self.selected.as_deref() == Some(sid) {
            remove_queued_optimistic_line(&mut self.lines, removed.optimistic_line.as_ref());
        }
        if self.queue_editor.as_ref().is_some_and(|editor| editor.snapshot.holds_local_head(sid, entry_id)) { self.queue_editor = None; }
        if emptied {
            self.local_queue_by_session.remove(sid);
        }
        if self.local_queue_flush_in_flight.as_deref() == Some(entry_id) {
            self.local_queue_flush_in_flight = None;
        }
        // TS resumeAfterExhaustedHeadChanged: dropping the head clears the
        // failure block so the next entry can flush (caller resumes).
        self.local_queue_retry_at = None;
        true
    }

    pub fn resume_local_queue_if_idle(&mut self, cx: &mut Context<Self>) {
        if self.queue_action_pending.as_ref().is_some_and(|pending| self.selected.as_deref() == Some(pending.session_id.as_str())) {
            return;
        }
        if self.is_running || self.starting || self.view_agent != "main" {
            return;
        }
        if self.local_queue_flush_in_flight.is_some() || self.pending_compact.is_some() {
            return;
        }
        if self
            .local_queue_retry_at
            .is_some_and(|at| at > std::time::Instant::now())
        {
            return;
        }
        self.flush_local_queue_head(cx);
    }

    pub fn flush_local_queue_head(&mut self, cx: &mut Context<Self>) {
        // TS flushQueueHead (usePromptPipeline.ts:911-939): a single entry
        // in flight; a head whose flush failures reached the max stays
        // queued and blocks the line instead of being discarded (only
        // compact heads are discarded after retries, flushCompactHead
        // :964-968; pending compacts keep their CompactQueued pathway).
        if self.local_queue_flush_in_flight.is_some() || self.pending_compact.is_some() {
            return;
        }
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let Some(entry) = self
            .local_queue_by_session
            .get(&sid)
            .and_then(|q| q.first().cloned())
        else {
            return;
        };
        if !local_queue_head_can_flush(&entry, &sid, self.queue_editor.as_ref().map(|editor| &editor.snapshot)) { return; }
        self.local_queue_flush_in_flight = Some(entry.id.clone());
        self.local_queue_retry_at = None;
        if let Err(error) = self.submit_native_prompt(UiCmd::FlushLocalQueued(
            entry.id.clone(), sid.clone(), expand_inline_pills(&entry.text, &entry.pills), entry.attachments.clone(),
            entry.skills.clone(), entry.swarm, entry.tower,
        ), entry.snapshot.clone()) {
            self.settle_local_queue_flush(&entry.id, &sid, false, &error, false);
        }
        cx.notify();
    }

    pub fn settle_local_queue_flush(&mut self, entry_id: &str, sid: &str, ok: bool, err: &str, failed_prompt: bool) {
        if self.local_queue_flush_in_flight.as_deref() == Some(entry_id) {
            self.local_queue_flush_in_flight = None;
        }
        if ok {
            let emptied = match self.local_queue_by_session.get_mut(sid) {
                Some(queue) => {
                    queue.retain(|e| e.id != entry_id);
                    queue.is_empty()
                }
                None => false,
            };
            if emptied {
                self.local_queue_by_session.remove(sid);
            }
            if self.selected.as_deref() == Some(sid) {
                self.is_running = true;
            }
            return;
        }
        // TS submitPromptInternal failure path pushes the send-failure
        // receipt per attempt (usePromptPipeline.ts:595 pushSendFailure ->
        // warnings pushOperationFailure "sendPrompt").
        self.push_operation_failure(
            "sendPrompt",
            err,
            Some(sid.to_string()),
            None,
            Some(err.to_string()),
        );
        if !self.sessions.iter().any(|s| s.id == sid) {
            // TS flush failure with the session gone clears the failure
            // record and does not restore the entry.
            let emptied = match self.local_queue_by_session.get_mut(sid) {
                Some(queue) => {
                    queue.retain(|e| e.id != entry_id);
                    queue.is_empty()
                }
                None => false,
            };
            if emptied {
                self.local_queue_by_session.remove(sid);
            }
            return;
        }
        let failures = match self.local_queue_by_session.get_mut(sid) {
            Some(queue) => queue
                .iter_mut()
                .find(|e| e.id == entry_id)
                .map(|e| {
                    e.flush_failures = e.flush_failures.saturating_add(1);
                    if failed_prompt { e.id = promptId::newPromptId(); }
                    e.flush_failures
                }),
            None => None,
        };
        if self.selected.as_deref() == Some(sid) {
            self.is_running = false;
        }
        if failures.is_some_and(|n| n < MAX_LOCAL_QUEUE_FLUSH_FAILURES) {
            self.local_queue_retry_at =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(1000));
        }
    }
}

pub fn local_queue_head_can_flush(entry: &LocalQueuedPrompt, session_id: &str, editor: Option<&QueueRecovery>) -> bool {
    entry.flush_failures < MAX_LOCAL_QUEUE_FLUSH_FAILURES
        && !editor.is_some_and(|editor| editor.holds_local_head(session_id, &entry.id))
}

pub fn remove_queued_optimistic_line(lines: &mut Vec<TurnLine>, marker: Option<&(usize, String)>) -> bool {
    let Some((index, text)) = marker else { return false; };
    if !lines.get(*index).is_some_and(|line| line.kind == 0 && line.id == "local" && line.text == *text) { return false; }
    lines.remove(*index);
    true
}

/// Pure decision helpers mirrored from `packages/app-client/src/client/usePromptPipeline.ts`.
pub fn delivery_for_send(tower_mode: bool, main_waitfor_waiting: bool) -> &'static str {
    if !tower_mode {
        return "queue";
    }
    if main_waitfor_waiting {
        "queue"
    } else {
        "steer"
    }
}

pub fn queue_held(
    worktree_holds_prompts: bool,
    worktree_blocks_send: bool,
    has_pending_held_prompt: bool,
    model_switch_held: bool,
    ignore_model_switch_hold: bool,
) -> bool {
    let worktree_gated = worktree_holds_prompts || worktree_blocks_send || has_pending_held_prompt;
    worktree_gated || (!ignore_model_switch_hold && model_switch_held)
}

pub fn would_enqueue_prompt(
    has_active_session: bool,
    is_queue_held: bool,
    backlog_clear: bool,
    delivery: &str,
) -> bool {
    if !has_active_session {
        return false;
    }
    if is_queue_held {
        return true;
    }
    !backlog_clear && delivery == "queue"
}

pub fn held_prompt_failure_key(session_id: &str, prompt_id: &str) -> String {
    format!("{session_id}\n{prompt_id}")
}

#[derive(Clone, Debug, Default)]
pub struct WorktreeWaiterRegistry {
    waiters: std::collections::HashMap<String, Vec<std::sync::mpsc::Sender<bool>>>,
}

impl WorktreeWaiterRegistry {
    pub fn register(&mut self, session_id: &str) -> std::sync::mpsc::Receiver<bool> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.waiters
            .entry(session_id.to_string())
            .or_default()
            .push(tx);
        rx
    }

    pub fn settle(&mut self, session_id: &str, ready: bool) -> usize {
        let Some(list) = self.waiters.remove(session_id) else {
            return 0;
        };
        let count = list.len();
        for tx in list {
            let _ = tx.send(ready);
        }
        count
    }
}

#[cfg(test)]
mod pipeline_logic_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn queued_optimistic_cleanup_requires_the_exact_local_row() {
        let mut lines = format_turn_lines(&[json!({"turn_id": "t", "items": [
            {"type": "user_message", "item_id": "server", "text": "same text"},
            {"type": "user_message", "item_id": "local", "text": "same text"}
        ]})]);
        assert_eq!(lines.len(), 2);
        assert!(!remove_queued_optimistic_line(&mut lines, Some(&(0, "same text".into()))));
        assert!(!remove_queued_optimistic_line(&mut lines, Some(&(9, "same text".into()))));
        assert!(!remove_queued_optimistic_line(&mut lines, Some(&(1, "other text".into()))));
        assert!(remove_queued_optimistic_line(&mut lines, Some(&(1, "same text".into()))));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, "server");
    }

    #[core::prelude::v1::test]
    fn resolves_delivery_queue_hold_and_worktree_waiters() {
        assert_eq!(delivery_for_send(false, false), "queue");
        assert_eq!(delivery_for_send(true, true), "queue");
        assert_eq!(delivery_for_send(true, false), "steer");

        assert!(queue_held(false, false, false, true, false));
        assert!(!queue_held(false, false, false, true, true));
        assert!(queue_held(true, false, false, false, true));

        assert!(!would_enqueue_prompt(false, true, false, "queue"));
        assert!(would_enqueue_prompt(true, true, true, "steer"));
        assert!(!would_enqueue_prompt(true, false, false, "steer"));
        assert!(would_enqueue_prompt(true, false, false, "queue"));
        assert_eq!(held_prompt_failure_key("s1", "p1"), "s1\np1");

        let mut reg = WorktreeWaiterRegistry::default();
        let rx1 = reg.register("s1");
        let rx2 = reg.register("s1");
        assert_eq!(reg.settle("s1", true), 2);
        assert_eq!(rx1.recv().ok(), Some(true));
        assert_eq!(rx2.recv().ok(), Some(true));
        assert_eq!(reg.settle("s1", false), 0);
    }
}

pub const MAX_QUEUE_FLUSH_FAILURES_PIPELINE: u32 = 3;
pub const COMPACT_RETRY_DELAY_MS: u64 = 1000;
pub const PROMPT_NOT_FOUND_CODE: i64 = 40402;
pub const PIPELINE_WORKSPACE_NOT_FOUND_CODE: i64 = 40410;
pub const PIPELINE_VALIDATION_FAILED_CODE: i64 = 40001;
pub const PIPELINE_WORKTREE_UNSUPPORTED_CODE: i64 = 40938;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineSkillActivation {
    pub name: String,
    pub path: Option<String>,
    pub args: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelinePromptEnvelope {
    pub text: String,
    pub snapshot: Option<Value>,
    pub attachments: Vec<Value>,
    pub skills: Vec<PipelineSkillActivation>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineQueuedPrompt {
    pub id: String,
    pub kind: Option<String>,
    pub text: String,
    pub snapshot: Option<Value>,
    pub attachments: Vec<Value>,
    pub skills: Vec<PipelineSkillActivation>,
    pub edit_text: Option<String>,
    pub instruction: Option<String>,
    pub enqueued_at: i64,
    pub compact_retries: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineHeldPrompt {
    pub prompt_id: String,
    pub kind: String,
    pub content: Vec<Value>,
    pub skills: Vec<PipelineSkillActivation>,
    pub skill: Option<PipelineSkillActivation>,
    pub metadata: Option<Value>,
    pub failure_msg: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineWorktreeSetup {
    pub purpose: Option<String>,
    pub started_at: Option<String>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineSession {
    pub id: String,
    pub cwd: String,
    pub model: String,
    pub workspace_id: Option<String>,
    pub has_worktree: bool,
    pub worktree_setup: Option<PipelineWorktreeSetup>,
    pub worktree_holds_prompts: bool,
    pub worktree_blocks_send: bool,
    pub held_prompt: Option<PipelineHeldPrompt>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineWorkspace {
    pub id: String,
    pub root: String,
    pub host_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineOptimisticMessage {
    pub id: String,
    pub session_id: String,
    pub content: Vec<Value>,
    pub skills: Vec<PipelineSkillActivation>,
    pub metadata: serde_json::Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipelineSendOutcome {
    Ok,
    Queued,
    Stopped,
    Rejected,
    Noop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipelineBacklog {
    Busy,
    LinedUp,
    Clear,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineSubmitResult {
    pub status: String,
    pub accepted_as: Option<String>,
    pub aborted: bool,
    pub prompt_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineSteerResult {
    pub steered: bool,
    pub prompt_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineUploadResult {
    pub file_id: String,
    pub name: String,
    pub media_type: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineError {
    pub code: Option<i64>,
    pub message: String,
    pub is_occupied: bool,
    pub is_abort: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineSubmitOpts {
    pub recover_conflicts: bool,
    pub through_worktree_hold: bool,
    pub delivery: Option<String>,
    pub edit_text: Option<String>,
    pub follow_tower_mode: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineQueueFailure {
    pub key: String,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipelineStartPromptResult {
    pub session_id: Option<String>,
    pub prompt_rejected: bool,
    pub prompt_stopped: bool,
    pub concurrent: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipelineStartSkillResult {
    pub session_id: Option<String>,
    pub activated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipelineQueueTarget {
    pub is_server: bool,
    pub id: String,
    pub key: String,
    pub index: Option<usize>,
    pub generation: u64,
}

pub fn same_worktree_setup(
    a: Option<&PipelineWorktreeSetup>,
    b: Option<&PipelineWorktreeSetup>,
) -> bool {
    a.and_then(|s| s.purpose.as_deref()) == b.and_then(|s| s.purpose.as_deref())
        && a.and_then(|s| s.started_at.as_deref()) == b.and_then(|s| s.started_at.as_deref())
}

pub trait PromptPipelineHost {
    fn active_session_id(&self) -> Option<String>;
    fn active_workspace_id(&self) -> Option<String>;
    fn session_of(&self, sid: &str) -> Option<PipelineSession>;
    fn workspace_of(&self, wid: &str) -> Option<PipelineWorkspace>;
    fn is_activity_idle(&self) -> bool;
    fn is_main_turn_running(&self, sid: &str) -> bool;
    fn has_unechoed_prompt(&self, sid: &str) -> bool;
    fn transcript_has_prompt(&self, sid: &str, prompt_id: &str) -> bool;
    fn is_compacting(&self, sid: &str) -> bool;
    fn is_queue_held_external(&self, sid: &str) -> bool;
    fn is_main_wait_for_waiting(&self, sid: &str) -> bool;
    fn prompt_id_to_abort(&self, sid: &str) -> Option<String>;
    fn tower_mode_enabled(&self, sid: &str) -> bool;
    fn plan_armed(&self, sid: &str) -> bool;
    fn set_plan_armed(&mut self, sid: &str, value: bool);
    fn plan_mode(&self, sid: &str) -> bool;
    fn set_plan_mode(&mut self, sid: &str, value: bool);
    fn set_tower_mode(&mut self, sid: &str, value: bool);
    fn goal_mode(&self, sid: &str) -> bool;
    fn set_goal_mode(&mut self, sid: &str, value: bool);
    fn pending_compaction_prompt_id(&self, sid: &str) -> Option<String>;
    fn set_pending_compaction(&mut self, sid: &str, prompt_id: Option<&str>, instruction: Option<&str>);
    fn auto_compacted_at(&self, sid: &str) -> Option<i64>;
    fn session_teardown_gen(&self, sid: &str) -> u64;
    fn note_submit_prep_start(&mut self, sid: &str);
    fn note_submit_prep_end(&mut self, sid: &str);
    fn profile_write_pending(&self, sid: &str) -> bool;
    fn in_flight(&self, sid: &str) -> bool;
    fn set_in_flight(&mut self, sid: &str, active: bool);
    fn is_continue_turn_starting(&self, sid: &str) -> bool;
    fn begin_continue_turn_start(&mut self, sid: &str);
    fn is_compact_flush_held(&self, sid: &str) -> bool;
    fn hold_compact_flush(&mut self, sid: &str);
    fn release_compact_flush(&mut self, sid: &str) -> bool;
    fn begin_compact_start(&mut self, sid: &str);
    fn settle_compact_start(&mut self, sid: &str);
    fn hold_compact_start_grace(&mut self, sid: &str);
    fn is_steer_in_flight(&self, sid: &str) -> bool;
    fn note_steer_start(&mut self, sid: &str);
    fn note_steer_settled(&mut self, sid: &str);
    fn server_queue_ids(&self, sid: &str) -> Vec<String>;
    fn drop_server_queue_entry(&mut self, sid: &str, prompt_id: &str);
    fn begin_server_queue_move(&mut self, sid: &str, from: &str, to: Option<&str>) -> bool;
    fn finish_server_queue_move(&mut self, sid: &str, from: &str, to: Option<&str>, accepted: bool);
    fn try_begin_starting_first_prompt(&mut self, ws_id: &str) -> bool;
    fn end_starting_first_prompt(&mut self, ws_id: &str);
    fn next_optimistic_msg_id(&mut self) -> String;
    fn next_prompt_id(&mut self) -> String;
    fn add_optimistic_message(&mut self, sid: &str, msg: PipelineOptimisticMessage);
    fn patch_optimistic_message(&mut self, sid: &str, msg_id: &str, patch: serde_json::Map<String, Value>);
    fn remove_optimistic_message(&mut self, sid: &str, msg_id: &str) -> Option<PipelineOptimisticMessage>;
    fn remove_optimistic_by_prompt_id(&mut self, sid: &str, prompt_id: &str);
    fn has_optimistic_flag(&self, sid: &str, prompt_id: &str, flag: &str) -> bool;
    fn set_held_first_prompt(&mut self, sid: &str, msg: PipelineOptimisticMessage);
    fn held_first_prompt_id(&self, sid: &str) -> Option<String>;
    fn release_held_first_prompt(&mut self, sid: &str) -> Option<PipelineOptimisticMessage>;
    fn persist_session_profile(&mut self, sid: &str, patch: &Value, preserve_draft_thinking: bool) -> bool;
    fn when_session_profile_settled(&mut self, sid: &str) -> bool;
    fn create_session_api(&mut self, ws: &PipelineWorkspace, model: Option<&str>, local: bool) -> Result<PipelineSession, PipelineError>;
    fn resolve_send_model(&self, current: Option<&str>, include_draft: bool) -> Option<String>;
    fn upsert_session_sorted(&mut self, session: &PipelineSession);
    fn select_session(&mut self, sid: &str, replace_url: bool);
    fn refresh_branches(&mut self, ws_id: &str);
    fn submit_prompt_api(&mut self, sid: &str, prompt_id: &str, content: &[Value], delivery: &str, skills: &[PipelineSkillActivation], metadata: Option<&Value>) -> Result<PipelineSubmitResult, PipelineError>;
    fn steer_prompt_api(&mut self, sid: &str, prompt_id: &str, content: &[Value], skills: &[PipelineSkillActivation], metadata: Option<&Value>) -> Result<PipelineSubmitResult, PipelineError>;
    fn steer_prompts_api(&mut self, sid: &str, prompt_ids: &[String]) -> Result<PipelineSteerResult, PipelineError>;
    fn abort_prompt_api(&mut self, sid: &str, prompt_id: &str) -> Result<bool, PipelineError>;
    fn abort_queued_prompt_api(&mut self, sid: &str, prompt_id: &str) -> Result<bool, PipelineError>;
    fn move_queued_prompt_api(&mut self, sid: &str, from: &str, to: Option<&str>) -> Result<(), PipelineError>;
    fn cancel_session_api(&mut self, sid: &str) -> Result<bool, PipelineError>;
    fn continue_session_api(&mut self, sid: &str) -> Result<(), PipelineError>;
    fn compact_session_api(&mut self, sid: &str, instruction: Option<&str>) -> Result<PipelineSubmitResult, PipelineError>;
    fn upload_file_api(&mut self, bytes: &[u8], name: &str, mime: &str, host_id: Option<&str>) -> Result<PipelineUploadResult, PipelineError>;
    fn session_worktree_action_api(&mut self, sid: &str, action: &str) -> Result<PipelineSession, PipelineError>;
    fn activate_skill_api(&mut self, sid: &str, skill_name: &str, args: Option<&str>, attachments: &[Value], skill_path: Option<&str>) -> bool;
    fn open_side_chat_on(&mut self, sid: &str, prompt_text: Option<&str>) -> (Option<String>, bool);
    fn push_operation_failure(&mut self, operation: &str, sid: Option<&str>, err: &str);
    fn push_send_failure(&mut self, operation: &str, sid: &str, err: &str);
    fn push_info_warning(&mut self, title: &str);
    fn update_session_worktree(&mut self, sid: &str, session: &PipelineSession);
    fn track_session_created(&mut self, is_worktree: bool);
    fn now_ms(&self) -> i64;
}

#[derive(Clone, Debug, Default)]
pub struct PromptPipelineController {
    pub modern: bool,
    pub unsent_stopped: std::collections::HashMap<String, bool>,
    pub imported_held_failures: std::collections::HashSet<String>,
    pub sent_to_worktree_hold: std::collections::HashMap<String, (String, PipelinePromptEnvelope)>,
    pub worktree_waiters: WorktreeWaiterRegistry,
    pub queued_by_session: std::collections::HashMap<String, Vec<PipelineQueuedPrompt>>,
    pub queue_failures: std::collections::HashMap<String, PipelineQueueFailure>,
    pub submits_in_flight: std::collections::HashMap<String, usize>,
    pub pending_queue_actions: std::collections::HashSet<String>,
}

impl PromptPipelineController {
    pub fn new(modern: bool) -> Self {
        Self {
            modern,
            ..Self::default()
        }
    }

    pub fn session_of(&self, host: &dyn PromptPipelineHost, sid: &str) -> Option<PipelineSession> {
        host.session_of(sid)
    }

    pub fn worktree_holds_prompts(&self, host: &dyn PromptPipelineHost, sid: &str) -> bool {
        self.session_of(host, sid).is_some_and(|s| s.worktree_holds_prompts)
    }

    pub fn worktree_blocks_send(&self, host: &dyn PromptPipelineHost, sid: &str) -> bool {
        self.session_of(host, sid).is_some_and(|s| s.worktree_blocks_send)
    }

    pub fn pending_held_prompt(&self, host: &dyn PromptPipelineHost, sid: &str) -> Option<PipelineHeldPrompt> {
        let held = self.session_of(host, sid)?.held_prompt?;
        if held.failure_msg.is_none() {
            Some(held)
        } else {
            None
        }
    }

    pub fn worktree_gated(&self, host: &dyn PromptPipelineHost, sid: &str) -> bool {
        self.worktree_holds_prompts(host, sid)
            || self.worktree_blocks_send(host, sid)
            || self.pending_held_prompt(host, sid).is_some()
    }

    pub fn queue_held_for(&self, host: &dyn PromptPipelineHost, sid: &str, ignore_model_switch_hold: bool) -> bool {
        queue_held(
            self.worktree_holds_prompts(host, sid),
            self.worktree_blocks_send(host, sid),
            self.pending_held_prompt(host, sid).is_some(),
            host.is_queue_held_external(sid) || crate::packages::app_client::src::stores::model_switch_confirm::holds_prompt_queue(sid),
            ignore_model_switch_hold,
        )
    }

    pub fn take_optimistic_message(&self, host: &mut dyn PromptPipelineHost, sid: &str, prompt_id: &str) -> Option<PipelineOptimisticMessage> {
        let msg = host.remove_optimistic_message(sid, prompt_id);
        msg
    }

    pub fn held_prompt_snapshot(&self, held: &PipelineHeldPrompt) -> Option<Value> {
        held.metadata.as_ref().and_then(|m| m.get("kimi_code_composer").cloned())
    }

    pub fn build_optimistic_user_message(
        &self,
        sid: &str,
        temp_id: &str,
        content: Vec<Value>,
        skills: Vec<PipelineSkillActivation>,
        extra_metadata: serde_json::Map<String, Value>,
    ) -> PipelineOptimisticMessage {
        let mut metadata = extra_metadata;
        metadata.insert("kimiWeb.optimisticUserMessage".to_string(), Value::Bool(true));
        if !skills.is_empty() {
            let acts: Vec<Value> = skills
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    serde_json::json!({
                        "activationId": format!("optimistic-{i}-{}", s.name),
                        "skillName": s.name,
                        "skillPath": s.path,
                        "skillArgs": s.args,
                    })
                })
                .collect();
            metadata.insert(
                "origin".to_string(),
                serde_json::json!({ "kind": "user", "skillActivations": acts }),
            );
        }
        PipelineOptimisticMessage {
            id: temp_id.to_string(),
            session_id: sid.to_string(),
            content,
            skills,
            metadata,
        }
    }

    pub fn held_prompt_message(&self, host: &mut dyn PromptPipelineHost, sid: &str, held: &PipelineHeldPrompt) -> PipelineOptimisticMessage {
        let mut metadata = serde_json::Map::new();
        metadata.insert("kimiWeb.promptId".to_string(), Value::String(held.prompt_id.clone()));
        if let Some(snapshot) = self.held_prompt_snapshot(held) {
            metadata.insert("kimiWeb.composerSnapshot".to_string(), snapshot);
        }
        let temp_id = host.next_optimistic_msg_id();
        if held.kind == "prompt" {
            return self.build_optimistic_user_message(sid, &temp_id, held.content.clone(), held.skills.clone(), metadata);
        }
        let skill = held.skill.clone().unwrap_or_default();
        let mut content = vec![serde_json::json!({
            "type": "text",
            "text": match skill.args.as_deref() {
                Some(args) if !args.is_empty() => format!("/{} {args}", skill.name),
                _ => format!("/{}", skill.name),
            }
        })];
        content.extend(held.content.clone());
        metadata.insert(
            "origin".to_string(),
            serde_json::json!({
                "kind": "skill_activation",
                "trigger": "user-slash",
                "skillName": skill.name,
                "skillPath": skill.path,
                "skillArgs": skill.args,
            }),
        );
        self.build_optimistic_user_message(sid, &temp_id, content, Vec::new(), metadata)
    }

    pub fn show_held_prompt(&self, host: &mut dyn PromptPipelineHost, sid: &str, held: &PipelineHeldPrompt) {
        if host.held_first_prompt_id(sid).as_deref() == Some(held.prompt_id.as_str()) {
            return;
        }
        let msg = self
            .take_optimistic_message(host, sid, &held.prompt_id)
            .unwrap_or_else(|| self.held_prompt_message(host, sid, held));
        host.set_held_first_prompt(sid, msg);
    }

    pub fn held_prompt_envelope(&self, sid: &str, held: &PipelineHeldPrompt) -> PipelinePromptEnvelope {
        if let Some((pid, env)) = self.sent_to_worktree_hold.get(sid) {
            if pid == &held.prompt_id {
                return env.clone();
            }
        }
        let snapshot = self.held_prompt_snapshot(held);
        if held.kind == "skill" {
            if let Some(skill) = &held.skill {
                let text = match skill.args.as_deref() {
                    Some(args) if !args.is_empty() => format!("/{} {args}", skill.name),
                    _ => format!("/{}", skill.name),
                };
                return PipelinePromptEnvelope {
                    text,
                    snapshot,
                    attachments: Vec::new(),
                    skills: vec![skill.clone()],
                };
            }
        }
        let text = held
            .content
            .iter()
            .filter_map(|c| c.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        PipelinePromptEnvelope {
            text,
            snapshot,
            attachments: Vec::new(),
            skills: held.skills.clone(),
        }
    }

    pub fn import_failed_held_prompt(&mut self, host: &mut dyn PromptPipelineHost, sid: &str, held: &PipelineHeldPrompt) {
        let key = held_prompt_failure_key(sid, &held.prompt_id);
        if !self.imported_held_failures.insert(key) {
            return;
        }
        let _ = self.take_optimistic_message(host, sid, &held.prompt_id);
        let env = self.held_prompt_envelope(sid, held);
        let queue = self.queued_by_session.entry(sid.to_string()).or_default();
        if !queue.iter().any(|e| e.id == held.prompt_id) {
            queue.push(PipelineQueuedPrompt {
                id: held.prompt_id.clone(),
                kind: None,
                text: env.text,
                snapshot: env.snapshot,
                attachments: env.attachments,
                skills: env.skills,
                edit_text: None,
                instruction: None,
                enqueued_at: host.now_ms(),
                compact_retries: 0,
            });
            self.queue_failures.insert(
                sid.to_string(),
                PipelineQueueFailure {
                    key: held.prompt_id.clone(),
                    count: MAX_QUEUE_FLUSH_FAILURES_PIPELINE,
                },
            );
        }
        host.push_send_failure("sendPrompt", sid, held.failure_msg.as_deref().unwrap_or(""));
    }

    pub fn settle_worktree_waiters(&mut self, sid: &str, ready: bool) -> usize {
        self.worktree_waiters.settle(sid, ready)
    }

    pub fn when_worktree_settles(&mut self, sid: &str) -> std::sync::mpsc::Receiver<bool> {
        self.worktree_waiters.register(sid)
    }

    pub fn sync_worktree_hold(&mut self, host: &mut dyn PromptPipelineHost, sid: &str) {
        let Some(session) = self.session_of(host, sid) else {
            self.sent_to_worktree_hold.remove(sid);
            let _ = host.release_held_first_prompt(sid);
            self.settle_worktree_waiters(sid, false);
            return;
        };
        let held = session.held_prompt.clone();
        if let Some(ref h) = held {
            if h.failure_msg.is_none() && !host.transcript_has_prompt(sid, &h.prompt_id) {
                self.show_held_prompt(host, sid, h);
                return;
            }
        }
        let shown = host.release_held_first_prompt(sid);
        if let Some(ref h) = held {
            if h.failure_msg.is_some() {
                self.import_failed_held_prompt(host, sid, h);
            }
        } else if let Some(msg) = shown {
            if !self.worktree_holds_prompts(host, sid) {
                host.add_optimistic_message(sid, msg);
            }
        }
        self.sent_to_worktree_hold.remove(sid);
        if self.worktree_holds_prompts(host, sid) || self.worktree_blocks_send(host, sid) {
            return;
        }
        if held.as_ref().is_none_or(|h| h.failure_msg.is_none()) {
            self.resume_queue_if_idle(host, sid);
        }
        self.settle_worktree_waiters(sid, true);
    }

    pub fn activate_skill(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        skill_name: &str,
        args: Option<&str>,
        attachments: &[Value],
        session_id: Option<&str>,
        snapshot: Option<Value>,
        skill_path: Option<&str>,
    ) -> bool {
        let active = host.active_session_id();
        let sid = session_id.or(active.as_deref());
        if let Some(sid) = sid {
            if self.worktree_blocks_send(host, sid) {
                return false;
            }
            if host.is_queue_held_external(sid) {
                let text = match args {
                    Some(a) if !a.is_empty() => format!("/{skill_name} {a}"),
                    _ => format!("/{skill_name}"),
                };
                let id = host.next_prompt_id();
                self.queued_by_session.entry(sid.to_string()).or_default().push(PipelineQueuedPrompt {
                    id,
                    kind: None,
                    text,
                    snapshot,
                    attachments: attachments.to_vec(),
                    skills: vec![PipelineSkillActivation {
                        name: skill_name.to_string(),
                        path: skill_path.map(str::to_string),
                        args: args.map(str::to_string),
                    }],
                    edit_text: None,
                    instruction: None,
                    enqueued_at: host.now_ms(),
                    compact_retries: 0,
                });
                return true;
            }
            return host.activate_skill_api(sid, skill_name, args, attachments, skill_path);
        }
        false
    }

    pub fn run_session_worktree_action(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        sid: &str,
        action: &str,
    ) -> bool {
        let before = self.session_of(host, sid).and_then(|s| s.worktree_setup);
        match host.session_worktree_action_api(sid, action) {
            Ok(session) => {
                let live = self.session_of(host, sid).and_then(|s| s.worktree_setup);
                let reply = session.worktree_setup.as_ref();
                let unchanged = same_worktree_setup(before.as_ref(), live.as_ref())
                    && before.as_ref().and_then(|s| s.status.as_deref())
                        == live.as_ref().and_then(|s| s.status.as_deref());
                let finishes_live = live.as_ref().and_then(|s| s.status.as_deref()) == Some("running")
                    && same_worktree_setup(live.as_ref(), reply)
                    && reply.and_then(|s| s.status.as_deref()) != Some("running");
                if unchanged || finishes_live {
                    host.update_session_worktree(sid, &session);
                    self.sync_worktree_hold(host, sid);
                }
                true
            }
            Err(err) => {
                host.push_operation_failure("sessionWorktree", Some(sid), &err.message);
                false
            }
        }
    }

    pub fn create_prompt_envelope(
        &self,
        text: &str,
        snapshot: Option<Value>,
        attachments: Vec<Value>,
        skills: Vec<PipelineSkillActivation>,
    ) -> PipelinePromptEnvelope {
        PipelinePromptEnvelope {
            text: text.to_string(),
            snapshot,
            attachments,
            skills,
        }
    }

    pub fn queued_prompt_envelope(&self, entry: &PipelineQueuedPrompt) -> PipelinePromptEnvelope {
        PipelinePromptEnvelope {
            text: entry.text.clone(),
            snapshot: entry.snapshot.clone(),
            attachments: entry.attachments.clone(),
            skills: entry.skills.clone(),
        }
    }

    pub fn create_session_in_workspace(
        &self,
        host: &mut dyn PromptPipelineHost,
        ws: &PipelineWorkspace,
        model: Option<&str>,
        local: bool,
    ) -> Result<PipelineSession, PipelineError> {
        match host.create_session_api(ws, model, local) {
            Ok(session) => Ok(session),
            Err(err) => {
                if !local
                    && (err.code == Some(PIPELINE_VALIDATION_FAILED_CODE)
                        || err.code == Some(PIPELINE_WORKTREE_UNSUPPORTED_CODE))
                {
                    host.refresh_branches(&ws.id);
                }
                Err(err)
            }
        }
    }

    pub fn create_draft_session(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        workspace_id: &str,
        local: bool,
    ) -> Result<Option<String>, PipelineError> {
        let Some(ws) = host.workspace_of(workspace_id) else {
            return Ok(None);
        };
        let draft_pick = host.resolve_send_model(None, true);
        let session = self.create_session_in_workspace(host, &ws, draft_pick.as_deref(), local)?;
        let sid = session.id.clone();
        let is_wt = session.has_worktree
            && session
                .worktree_setup
                .as_ref()
                .and_then(|s| s.status.as_deref())
                != Some("local");
        host.upsert_session_sorted(&session);
        host.track_session_created(is_wt);
        host.select_session(&sid, true);
        Ok(Some(sid))
    }

    pub fn start_session_and_send_prompt(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        workspace_id: &str,
        prompt: &PipelinePromptEnvelope,
    ) -> PipelineStartPromptResult {
        if !host.try_begin_starting_first_prompt(workspace_id) {
            return PipelineStartPromptResult {
                session_id: None,
                prompt_rejected: false,
                prompt_stopped: false,
                concurrent: true,
            };
        }
        let mut created_id = None;
        let result = (|| {
            let sid = match self.create_draft_session(host, workspace_id, false) {
                Ok(Some(id)) => id,
                Ok(None) => {
                    return PipelineStartPromptResult {
                        session_id: None,
                        prompt_rejected: false,
                        prompt_stopped: false,
                        concurrent: false,
                    };
                }
                Err(err) => {
                    host.push_operation_failure("startSessionAndSendPrompt", None, &err.message);
                    return PipelineStartPromptResult {
                        session_id: None,
                        prompt_rejected: false,
                        prompt_stopped: false,
                        concurrent: false,
                    };
                }
            };
            created_id = Some(sid.clone());
            let outcome = self.submit_prompt_internal(
                host,
                &sid,
                prompt,
                &PipelineSubmitOpts {
                    through_worktree_hold: true,
                    ..PipelineSubmitOpts::default()
                },
            );
            PipelineStartPromptResult {
                session_id: created_id.clone(),
                prompt_rejected: outcome == PipelineSendOutcome::Rejected,
                prompt_stopped: outcome == PipelineSendOutcome::Stopped,
                concurrent: false,
            }
        })();
        host.end_starting_first_prompt(workspace_id);
        result
    }

    pub fn start_session_and_activate_skill(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        workspace_id: &str,
        skill_name: &str,
        args: Option<&str>,
        attachments: &[Value],
        skill_path: Option<&str>,
    ) -> PipelineStartSkillResult {
        if !host.try_begin_starting_first_prompt(workspace_id) {
            return PipelineStartSkillResult {
                session_id: None,
                activated: false,
            };
        }
        let result = match self.create_draft_session(host, workspace_id, false) {
            Ok(Some(sid)) => {
                let activated = host.activate_skill_api(&sid, skill_name, args, attachments, skill_path);
                PipelineStartSkillResult {
                    session_id: Some(sid),
                    activated,
                }
            }
            Ok(None) => PipelineStartSkillResult {
                session_id: None,
                activated: false,
            },
            Err(err) => {
                host.push_operation_failure("startSessionAndActivateSkill", None, &err.message);
                PipelineStartSkillResult {
                    session_id: None,
                    activated: false,
                }
            }
        };
        host.end_starting_first_prompt(workspace_id);
        result
    }

    pub fn start_session_and_open_side_chat(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        workspace_id: &str,
        prompt_text: Option<&str>,
    ) -> Option<(String, Option<String>, bool)> {
        if !host.try_begin_starting_first_prompt(workspace_id) {
            return None;
        }
        let res = match self.create_draft_session(host, workspace_id, true) {
            Ok(Some(sid)) => {
                let (target, sent) = host.open_side_chat_on(&sid, prompt_text);
                Some((sid, target, sent))
            }
            Ok(None) => None,
            Err(err) => {
                host.push_operation_failure("startSessionAndOpenSideChat", None, &err.message);
                None
            }
        };
        host.end_starting_first_prompt(workspace_id);
        res
    }

    pub fn roll_back_submit(&self, host: &mut dyn PromptPipelineHost, sid: &str, temp_id: &str) -> PipelineSendOutcome {
        let _ = host.remove_optimistic_message(sid, temp_id);
        PipelineSendOutcome::Rejected
    }

    pub fn main_busy(&self, host: &dyn PromptPipelineHost, sid: &str) -> bool {
        host.in_flight(sid)
            || host.is_main_turn_running(sid)
            || host.has_unechoed_prompt(sid)
            || (self.modern && (host.is_continue_turn_starting(sid) || host.is_compacting(sid)))
    }

    pub fn settle_session_settings(&self, host: &mut dyn PromptPipelineHost, sid: &str) -> bool {
        host.when_session_profile_settled(sid)
    }

    pub fn commit_armed_plan_mode(&self, host: &mut dyn PromptPipelineHost, sid: &str) -> bool {
        if !host.plan_armed(sid) {
            return true;
        }
        host.set_plan_armed(sid, false);
        if host.plan_mode(sid) {
            return true;
        }
        let patch = serde_json::json!({ "planMode": true, "towerMode": false });
        if !host.persist_session_profile(sid, &patch, false) {
            return false;
        }
        host.set_plan_mode(sid, true);
        host.set_tower_mode(sid, false);
        true
    }

    pub fn begin_submit_flight(&mut self, host: &mut dyn PromptPipelineHost, sid: &str) -> u64 {
        let gen = host.session_teardown_gen(sid);
        host.note_submit_prep_start(sid);
        *self.submits_in_flight.entry(sid.to_string()).or_insert(0) += 1;
        host.set_in_flight(sid, true);
        gen
    }

    fn end_submit_flight(&mut self, host: &mut dyn PromptPipelineHost, sid: &str) {
        let remaining = self
            .submits_in_flight
            .get(sid)
            .copied()
            .unwrap_or(1)
            .saturating_sub(1);
        if remaining > 0 {
            self.submits_in_flight.insert(sid.to_string(), remaining);
        } else {
            self.submits_in_flight.remove(sid);
            host.set_in_flight(sid, false);
        }
        host.note_submit_prep_end(sid);
    }

    pub fn queued_on_server(&self, host: &dyn PromptPipelineHost, sid: &str, prompt_id: &str) -> bool {
        host.server_queue_ids(sid).iter().any(|id| id == prompt_id)
    }

    pub fn prompt_backlog(&self, host: &dyn PromptPipelineHost, sid: &str, ignore_model_switch_hold: bool) -> PipelineBacklog {
        if !host.is_activity_idle()
            || host.in_flight(sid)
            || host.is_continue_turn_starting(sid)
            || host.is_compacting(sid)
            || host.pending_compaction_prompt_id(sid).is_some()
            || self.queue_held_for(host, sid, ignore_model_switch_hold)
            || !host.server_queue_ids(sid).is_empty()
        {
            return PipelineBacklog::Busy;
        }
        let local_len = self.queued_by_session.get(sid).map(Vec::len).unwrap_or(0);
        if host.is_compact_flush_held(sid) || local_len > 0 || host.is_steer_in_flight(sid) {
            return PipelineBacklog::LinedUp;
        }
        PipelineBacklog::Clear
    }

    pub fn steers_into_running_turn(&self, host: &dyn PromptPipelineHost, sid: &str) -> bool {
        host.tower_mode_enabled(sid)
    }

    pub fn delivery_for_send_session(&self, host: &dyn PromptPipelineHost, sid: &str) -> &'static str {
        delivery_for_send(
            self.steers_into_running_turn(host, sid),
            host.is_main_wait_for_waiting(sid),
        )
    }

    pub fn profile_write_pending(&self, host: &dyn PromptPipelineHost, sid: &str) -> bool {
        host.profile_write_pending(sid)
    }

    pub fn would_enqueue_prompt_session(&self, host: &dyn PromptPipelineHost, sid: Option<&str>) -> bool {
        let active = host.active_session_id();
        let Some(target) = sid.or(active.as_deref()) else {
            return false;
        };
        would_enqueue_prompt(
            true,
            self.queue_held_for(host, target, false),
            self.prompt_backlog(host, target, false) == PipelineBacklog::Clear,
            self.delivery_for_send_session(host, target),
        )
    }

    pub fn would_steer_prompt_session(&self, host: &dyn PromptPipelineHost, sid: Option<&str>) -> bool {
        let active = host.active_session_id();
        let Some(target) = sid.or(active.as_deref()) else {
            return false;
        };
        if self.queue_held_for(host, target, false) {
            return false;
        }
        self.prompt_backlog(host, target, false) != PipelineBacklog::Clear
            && self.delivery_for_send_session(host, target) == "steer"
    }

    pub fn submit_prompt_internal(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        sid: &str,
        prompt: &PipelinePromptEnvelope,
        opts: &PipelineSubmitOpts,
    ) -> PipelineSendOutcome {
        let blocked = if opts.through_worktree_hold {
            self.worktree_blocks_send(host, sid)
        } else {
            self.queue_held_for(host, sid, false)
        };
        if blocked {
            return PipelineSendOutcome::Rejected;
        }
        let gen_at_entry = self.begin_submit_flight(host, sid);
        let mut delivery = opts.delivery.clone().unwrap_or_else(|| "queue".to_string());
        let temp_id = host.next_optimistic_msg_id();
        let prompt_id = host.next_prompt_id();
        self.unsent_stopped.insert(prompt_id.clone(), false);
        let (content, metadata) = match prepare_pipeline_prompt(prompt) {
            Ok(prepared) => prepared,
            Err(error) => {
                host.push_send_failure("sendPrompt", sid, &error);
                self.unsent_stopped.remove(&prompt_id);
                self.end_submit_flight(host, sid);
                return PipelineSendOutcome::Rejected;
            }
        };
        let mut meta = serde_json::Map::new();
        meta.insert("kimiWeb.promptId".to_string(), Value::String(prompt_id.clone()));
        meta.insert("kimiWeb.unanswered".to_string(), Value::Bool(true));
        if delivery == "steer" {
            meta.insert("kimiWeb.steered".to_string(), Value::Bool(true));
            meta.insert("kimiWeb.steerPhase".to_string(), Value::String("sending".to_string()));
        }
        if let Some(snap) = &prompt.snapshot {
            meta.insert("kimiWeb.composerSnapshot".to_string(), snap.clone());
        }
        host.add_optimistic_message(
            sid,
            self.build_optimistic_user_message(sid, &temp_id, content.clone(), prompt.skills.clone(), meta),
        );

        let outcome = (|| -> PipelineSendOutcome {
            if !self.commit_armed_plan_mode(host, sid) {
                let _ = self.roll_back_submit(host, sid, &temp_id);
                return if self.unsent_stopped.get(&prompt_id).copied().unwrap_or(false) {
                    PipelineSendOutcome::Ok
                } else {
                    PipelineSendOutcome::Rejected
                };
            }
            if host.goal_mode(sid) && !prompt.text.is_empty() {
                let patch = serde_json::json!({
                    "goalObjective": prompt.text.trim(),
                    "planMode": false,
                    "towerMode": false,
                });
                if !host.persist_session_profile(sid, &patch, false) {
                    let _ = self.roll_back_submit(host, sid, &temp_id);
                    return PipelineSendOutcome::Rejected;
                }
                host.set_plan_mode(sid, false);
                host.set_tower_mode(sid, false);
                host.set_goal_mode(sid, false);
            }
            if !self.settle_session_settings(host, sid) {
                let _ = self.roll_back_submit(host, sid, &temp_id);
                return PipelineSendOutcome::Rejected;
            }
            if opts.follow_tower_mode {
                delivery = self.delivery_for_send_session(host, sid).to_string();
            }
            if host.session_teardown_gen(sid) != gen_at_entry
                || self.unsent_stopped.get(&prompt_id).copied().unwrap_or(false)
            {
                let _ = self.roll_back_submit(host, sid, &temp_id);
                return if self.unsent_stopped.get(&prompt_id).copied().unwrap_or(false) {
                    PipelineSendOutcome::Ok
                } else {
                    PipelineSendOutcome::Rejected
                };
            }
            self.unsent_stopped.remove(&prompt_id);
            match host.submit_prompt_api(sid, &prompt_id, &content, &delivery, &prompt.skills, metadata.as_ref()) {
                Ok(res) if res.status == "failed" => {
                    let _ = self.roll_back_submit(host, sid, &temp_id);
                    host.push_send_failure("sendPrompt", sid, "Prompt failed");
                    PipelineSendOutcome::Rejected
                }
                Ok(res) if res.aborted => {
                    let _ = self.roll_back_submit(host, sid, &temp_id);
                    PipelineSendOutcome::Stopped
                }
                Ok(res) => {
                    if opts.through_worktree_hold {
                        self.sent_to_worktree_hold
                            .insert(sid.to_string(), (prompt_id.clone(), prompt.clone()));
                        return PipelineSendOutcome::Ok;
                    }
                    let mut patch = serde_json::Map::new();
                    patch.insert("kimiWeb.unanswered".to_string(), Value::Null);
                    if res.accepted_as.as_deref() == Some("queue") {
                        patch.insert("kimiWeb.queued".to_string(), Value::Bool(true));
                        host.patch_optimistic_message(sid, &temp_id, patch);
                        PipelineSendOutcome::Queued
                    } else if res.accepted_as.as_deref() == Some("steer") {
                        patch.insert("kimiWeb.steered".to_string(), Value::Bool(true));
                        patch.insert("kimiWeb.steerPhase".to_string(), Value::String("accepted".to_string()));
                        host.patch_optimistic_message(sid, &temp_id, patch);
                        PipelineSendOutcome::Ok
                    } else {
                        host.patch_optimistic_message(sid, &temp_id, patch);
                        PipelineSendOutcome::Ok
                    }
                }
                Err(err) => {
                    if !opts.through_worktree_hold && host.transcript_has_prompt(sid, &prompt_id) {
                        let _ = host.remove_optimistic_message(sid, &temp_id);
                        return PipelineSendOutcome::Ok;
                    }
                    if !opts.through_worktree_hold && self.queued_on_server(host, sid, &prompt_id) {
                        let mut patch = serde_json::Map::new();
                        patch.insert("kimiWeb.queued".to_string(), Value::Bool(true));
                        host.patch_optimistic_message(sid, &temp_id, patch);
                        return PipelineSendOutcome::Queued;
                    }
                    let _ = self.roll_back_submit(host, sid, &temp_id);
                    if !(opts.recover_conflicts && err.is_occupied) {
                        let op = if delivery == "steer" { "steer" } else { "sendPrompt" };
                        host.push_send_failure(op, sid, &err.message);
                    }
                    PipelineSendOutcome::Rejected
                }
            }
        })();
        self.unsent_stopped.remove(&prompt_id);
        self.end_submit_flight(host, sid);
        if matches!(outcome, PipelineSendOutcome::Ok | PipelineSendOutcome::Stopped) {
            self.resume_queue_if_idle(host, sid);
        }
        outcome
    }

    pub fn enqueue(&mut self, host: &mut dyn PromptPipelineHost, prompt: &PipelinePromptEnvelope, edit_text: Option<&str>) {
        let Some(sid) = host.active_session_id() else {
            return;
        };
        let id = host.next_prompt_id();
        self.queued_by_session.entry(sid).or_default().push(PipelineQueuedPrompt {
            id,
            kind: None,
            text: prompt.text.clone(),
            snapshot: prompt.snapshot.clone(),
            attachments: prompt.attachments.clone(),
            skills: prompt.skills.clone(),
            edit_text: edit_text.map(str::to_string),
            instruction: None,
            enqueued_at: host.now_ms(),
            compact_retries: 0,
        });
    }

    pub fn send_prompt(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        prompt: &PipelinePromptEnvelope,
        edit_text: Option<&str>,
        recover_conflicts: bool,
        force_queue: bool,
    ) -> PipelineSendOutcome {
        let Some(sid) = host.active_session_id() else {
            return PipelineSendOutcome::Rejected;
        };
        if self.worktree_blocks_send(host, &sid) {
            return PipelineSendOutcome::Rejected;
        }
        let local_nonempty = self.queued_by_session.get(&sid).is_some_and(|q| !q.is_empty());
        if self.modern {
            if self.queue_held_for(host, &sid, false) || host.is_compact_flush_held(&sid) || local_nonempty {
                self.enqueue(host, prompt, edit_text);
                if self.prompt_backlog(host, &sid, false) == PipelineBacklog::LinedUp {
                    self.flush_queue_head(host, &sid);
                }
                return PipelineSendOutcome::Queued;
            }
        } else {
            if self.worktree_gated(host, &sid) {
                self.enqueue(host, prompt, edit_text);
                return PipelineSendOutcome::Queued;
            }
            let backlog = self.prompt_backlog(host, &sid, false);
            if backlog != PipelineBacklog::Clear {
                if !force_queue && self.steers_into_running_turn(host, &sid) {
                    return self.steer_prompt_now(host, &sid, prompt, edit_text);
                }
                self.enqueue(host, prompt, edit_text);
                if backlog == PipelineBacklog::LinedUp {
                    self.flush_queue_head(host, &sid);
                }
                return PipelineSendOutcome::Queued;
            }
        }
        let delivery = if force_queue {
            "queue"
        } else {
            self.delivery_for_send_session(host, &sid)
        };
        self.submit_prompt_internal(
            host,
            &sid,
            prompt,
            &PipelineSubmitOpts {
                recover_conflicts,
                through_worktree_hold: false,
                delivery: Some(delivery.to_string()),
                edit_text: edit_text.map(str::to_string),
                follow_tower_mode: !force_queue,
            },
        )
    }

    pub fn run_steer_into_turn(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        sid: &str,
        prompt: &PipelinePromptEnvelope,
        direct: bool,
    ) -> PipelineSendOutcome {
        host.note_steer_start(sid);
        let outcome = (|| {
            if !self.main_busy(host, sid) && host.is_activity_idle() && !host.is_main_wait_for_waiting(sid) {
                return self.submit_prompt_internal(
                    host,
                    sid,
                    prompt,
                    &PipelineSubmitOpts {
                        delivery: Some("steer".to_string()),
                        ..PipelineSubmitOpts::default()
                    },
                );
            }
            let (content, metadata) = match prepare_pipeline_prompt(prompt) {
                Ok(prepared) => prepared,
                Err(error) => { host.push_send_failure("steer", sid, &error); return PipelineSendOutcome::Rejected; }
            };
            let temp_id = host.next_optimistic_msg_id();
            let prompt_id = host.next_prompt_id();
            let mut meta = serde_json::Map::new();
            meta.insert("kimiWeb.steered".to_string(), Value::Bool(true));
            meta.insert("kimiWeb.steerPhase".to_string(), Value::String("sending".to_string()));
            meta.insert("kimiWeb.promptId".to_string(), Value::String(prompt_id.clone()));
            host.add_optimistic_message(
                sid,
                self.build_optimistic_user_message(sid, &temp_id, content.clone(), prompt.skills.clone(), meta),
            );
            let gen_at_entry = host.session_teardown_gen(sid);
            host.note_submit_prep_start(sid);
            let result = if !self.settle_session_settings(host, sid)
                || host.session_teardown_gen(sid) != gen_at_entry
            {
                let _ = host.remove_optimistic_message(sid, &temp_id);
                PipelineSendOutcome::Rejected
            } else {
                let api_res = if direct {
                    host.steer_prompt_api(sid, &prompt_id, &content, &prompt.skills, metadata.as_ref())
                } else {
                    host.submit_prompt_api(sid, &prompt_id, &content, "steer", &prompt.skills, metadata.as_ref())
                };
                match api_res {
                    Ok(res) if res.status == "failed" => {
                        let _ = host.remove_optimistic_message(sid, &temp_id);
                        host.push_send_failure("steer", sid, "Steer failed");
                        PipelineSendOutcome::Rejected
                    }
                    Ok(res) if direct || res.accepted_as.as_deref() == Some("steer") || (res.accepted_as.as_deref() != Some("queue") && res.status != "queued") => {
                        let mut patch = serde_json::Map::new();
                        patch.insert("kimiWeb.steered".to_string(), Value::Bool(true));
                        patch.insert("kimiWeb.steerPhase".to_string(), Value::String("accepted".to_string()));
                        host.patch_optimistic_message(sid, &temp_id, patch);
                        PipelineSendOutcome::Ok
                    }
                    Ok(_) => {
                        if let Ok(sr) = host.steer_prompts_api(sid, &[prompt_id.clone()]) {
                            let mut patch = serde_json::Map::new();
                            if sr.steered && sr.prompt_ids.contains(&prompt_id) {
                                patch.insert("kimiWeb.steerPhase".to_string(), Value::String("accepted".to_string()));
                            } else {
                                patch.insert("kimiWeb.steered".to_string(), Value::Null);
                            }
                            host.patch_optimistic_message(sid, &temp_id, patch);
                        }
                        PipelineSendOutcome::Ok
                    }
                    Err(err) => {
                        if host.transcript_has_prompt(sid, &prompt_id) {
                            let _ = host.remove_optimistic_message(sid, &temp_id);
                            PipelineSendOutcome::Ok
                        } else if self.queued_on_server(host, sid, &prompt_id) {
                            let mut patch = serde_json::Map::new();
                            patch.insert("kimiWeb.queued".to_string(), Value::Bool(true));
                            patch.insert("kimiWeb.steered".to_string(), Value::Null);
                            host.patch_optimistic_message(sid, &temp_id, patch);
                            PipelineSendOutcome::Queued
                        } else {
                            let _ = host.remove_optimistic_message(sid, &temp_id);
                            host.push_send_failure("steer", sid, &err.message);
                            PipelineSendOutcome::Rejected
                        }
                    }
                }
            };
            host.note_submit_prep_end(sid);
            result
        })();
        host.note_steer_settled(sid);
        outcome
    }

    pub fn resume_queue_if_idle(&mut self, host: &mut dyn PromptPipelineHost, sid: &str) {
        if host.is_steer_in_flight(sid) || self.main_busy(host, sid) {
            return;
        }
        self.flush_queue_head(host, sid);
    }

    pub fn steer_prompt(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        prompt: &PipelinePromptEnvelope,
        edit_text: Option<&str>,
        target_sid: Option<&str>,
    ) -> PipelineSendOutcome {
        let active = host.active_session_id();
        let Some(sid) = target_sid.or(active.as_deref()) else {
            return if self.modern {
                PipelineSendOutcome::Rejected
            } else {
                PipelineSendOutcome::Noop
            };
        };
        if self.modern && self.worktree_blocks_send(host, sid) {
            return PipelineSendOutcome::Rejected;
        }
        if self.queue_held_for(host, sid, false) {
            self.enqueue(host, prompt, edit_text);
            return PipelineSendOutcome::Queued;
        }
        if self.modern && self.queued_by_session.get(sid).is_none_or(Vec::is_empty) {
            return self.submit_prompt_internal(
                host,
                sid,
                prompt,
                &PipelineSubmitOpts {
                    delivery: Some("steer".to_string()),
                    edit_text: edit_text.map(str::to_string),
                    ..PipelineSubmitOpts::default()
                },
            );
        }
        self.steer_prompt_now(host, sid, prompt, edit_text)
    }

    pub fn steer_prompt_direct(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        prompt: &PipelinePromptEnvelope,
        target_sid: Option<&str>,
    ) -> PipelineSendOutcome {
        let active = host.active_session_id();
        let Some(sid) = target_sid.or(active.as_deref()) else {
            return PipelineSendOutcome::Noop;
        };
        let outcome = self.run_steer_into_turn(host, sid, prompt, true);
        if outcome != PipelineSendOutcome::Ok {
            self.resume_queue_if_idle(host, sid);
        }
        outcome
    }

    pub fn steer_prompt_now(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        sid: &str,
        live_prompt: &PipelinePromptEnvelope,
        live_edit_text: Option<&str>,
    ) -> PipelineSendOutcome {
        let entries = self.queued_by_session.get(sid).cloned().unwrap_or_default();
        let barrier = entries.iter().position(|e| e.kind.as_deref() == Some("compact"));
        let (queue, rest): (Vec<_>, Vec<_>) = match barrier {
            Some(idx) => (entries[..idx].to_vec(), entries[idx..].to_vec()),
            None => (entries, Vec::new()),
        };
        let live_queued = barrier.is_some();
        let mut next_rest = rest;
        if live_queued {
            next_rest.push(PipelineQueuedPrompt {
                id: host.next_prompt_id(),
                kind: None,
                text: live_prompt.text.clone(),
                snapshot: live_prompt.snapshot.clone(),
                attachments: live_prompt.attachments.clone(),
                skills: live_prompt.skills.clone(),
                edit_text: live_edit_text.map(str::to_string),
                instruction: None,
                enqueued_at: host.now_ms(),
                compact_retries: 0,
            });
        }
        let mut parts: Vec<String> = queue
            .iter()
            .map(|q| q.text.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let mut attachments = Vec::new();
        let mut skills = Vec::new();
        for q in &queue {
            attachments.extend(q.attachments.clone());
            skills.extend(q.skills.clone());
        }
        if !live_queued {
            if !live_prompt.text.trim().is_empty() {
                parts.push(live_prompt.text.trim().to_string());
            }
            attachments.extend(live_prompt.attachments.clone());
            skills.extend(live_prompt.skills.clone());
        }
        if parts.is_empty() && attachments.is_empty() {
            return if live_queued {
                PipelineSendOutcome::Queued
            } else {
                PipelineSendOutcome::Noop
            };
        }
        self.queued_by_session.insert(sid.to_string(), next_rest);
        let merged = PipelinePromptEnvelope {
            text: parts.join("\n\n"),
            snapshot: live_prompt.snapshot.clone(),
            attachments,
            skills,
        };
        let outcome = self.run_steer_into_turn(host, sid, &merged, false);
        if outcome == PipelineSendOutcome::Rejected && !queue.is_empty() {
            let mut restored = queue;
            restored.extend(self.queued_by_session.remove(sid).unwrap_or_default());
            self.queued_by_session.insert(sid.to_string(), restored);
        }
        if !matches!(outcome, PipelineSendOutcome::Ok | PipelineSendOutcome::Queued) {
            self.resume_queue_if_idle(host, sid);
        }
        if live_queued {
            PipelineSendOutcome::Queued
        } else {
            outcome
        }
    }

    pub fn queue_target(&self, host: &dyn PromptPipelineHost, sid: &str, id: &str) -> Option<PipelineQueueTarget> {
        let generation = host.session_teardown_gen(sid);
        let key = format!("{sid}\n{generation}\n{id}");
        if self.pending_queue_actions.contains(&key) || host.transcript_has_prompt(sid, id) {
            return None;
        }
        if host.has_optimistic_flag(sid, id, "kimiWeb.steered") {
            return None;
        }
        if host.server_queue_ids(sid).iter().any(|q| q == id) {
            return Some(PipelineQueueTarget {
                is_server: true,
                id: id.to_string(),
                key,
                index: None,
                generation,
            });
        }
        let idx = self
            .queued_by_session
            .get(sid)
            .and_then(|q| q.iter().position(|e| e.id == id))?;
        Some(PipelineQueueTarget {
            is_server: false,
            id: id.to_string(),
            key,
            index: Some(idx),
            generation,
        })
    }

    pub fn discard_queued_prompt(&mut self, host: &mut dyn PromptPipelineHost, sid: &str, id: &str) {
        host.drop_server_queue_entry(sid, id);
        host.remove_optimistic_by_prompt_id(sid, id);
    }

    pub fn steer_queued_now(&mut self, host: &mut dyn PromptPipelineHost, sid: &str, id: &str) -> PipelineSendOutcome {
        let Some(pos) = self
            .queued_by_session
            .get(sid)
            .and_then(|q| q.iter().position(|e| e.id == id))
        else {
            return PipelineSendOutcome::Rejected;
        };
        let entry = self.queued_by_session.get(sid).unwrap()[pos].clone();
        if entry.kind.as_deref() == Some("compact") {
            return PipelineSendOutcome::Rejected;
        }
        if entry.text.trim().is_empty() && entry.attachments.is_empty() {
            return PipelineSendOutcome::Rejected;
        }
        if self.queue_held_for(host, sid, false) {
            return PipelineSendOutcome::Queued;
        }
        let gen = host.session_teardown_gen(sid);
        if let Some(q) = self.queued_by_session.get_mut(sid) {
            q.remove(pos);
        }
        let env = self.queued_prompt_envelope(&entry);
        let outcome = if self.modern {
            self.submit_prompt_internal(
                host,
                sid,
                &env,
                &PipelineSubmitOpts {
                    delivery: Some("steer".to_string()),
                    edit_text: entry.edit_text.clone(),
                    ..PipelineSubmitOpts::default()
                },
            )
        } else {
            self.run_steer_into_turn(host, sid, &env, false)
        };
        if gen != host.session_teardown_gen(sid) {
            return PipelineSendOutcome::Rejected;
        }
        if outcome == PipelineSendOutcome::Rejected && self.session_of(host, sid).is_some() {
            let q = self.queued_by_session.entry(sid.to_string()).or_default();
            let at = pos.min(q.len());
            q.insert(at, entry);
        }
        if !self.modern && !matches!(outcome, PipelineSendOutcome::Ok | PipelineSendOutcome::Queued) {
            self.resume_queue_if_idle(host, sid);
        }
        outcome
    }

    pub fn steer_queued(&mut self, host: &mut dyn PromptPipelineHost, id: &str) -> PipelineSendOutcome {
        let Some(sid) = host.active_session_id() else {
            return PipelineSendOutcome::Rejected;
        };
        let Some(item) = self.queue_target(host, &sid, id) else {
            return PipelineSendOutcome::Rejected;
        };
        if !item.is_server {
            self.pending_queue_actions.insert(item.key.clone());
            let out = self.steer_queued_now(host, &sid, &item.id);
            self.pending_queue_actions.remove(&item.key);
            return out;
        }
        match host.steer_prompts_api(&sid, &[item.id.clone()]) {
            Ok(sr) if sr.steered && sr.prompt_ids.contains(&item.id) => {
                host.drop_server_queue_entry(&sid, &item.id);
                PipelineSendOutcome::Ok
            }
            Ok(_) => PipelineSendOutcome::Rejected,
            Err(err) => {
                if host.transcript_has_prompt(&sid, &item.id)
                    || (err.code == Some(PROMPT_NOT_FOUND_CODE) && self.queued_on_server(host, &sid, &item.id))
                {
                    self.discard_queued_prompt(host, &sid, &item.id);
                    return if host.transcript_has_prompt(&sid, &item.id) {
                        PipelineSendOutcome::Ok
                    } else {
                        PipelineSendOutcome::Rejected
                    };
                }
                host.push_operation_failure("steerQueued", Some(&sid), &err.message);
                PipelineSendOutcome::Rejected
            }
        }
    }

    pub fn upload_image(
        &self,
        host: &mut dyn PromptPipelineHost,
        bytes: &[u8],
        name: &str,
        mime: &str,
        host_id: Option<&str>,
    ) -> Option<PipelineUploadResult> {
        match host.upload_file_api(bytes, name, mime, host_id) {
            Ok(res) => Some(res),
            Err(err) => {
                if !err.is_abort {
                    host.push_operation_failure("uploadImage", None, &err.message);
                }
                None
            }
        }
    }

    pub fn flush_compact_head(&mut self, host: &mut dyn PromptPipelineHost, sid: &str, item: &PipelineQueuedPrompt) {
        if host.is_compact_flush_held(sid) || host.is_compacting(sid) {
            return;
        }
        if let Some(auto_at) = host.auto_compacted_at(sid) {
            if auto_at >= item.enqueued_at {
                if let Some(q) = self.queued_by_session.get_mut(sid) {
                    if !q.is_empty() {
                        q.remove(0);
                    }
                }
                host.push_info_warning("commands.compactQueue.skippedAuto");
                self.flush_queue_head(host, sid);
                return;
            }
        }
        if let Some(q) = self.queued_by_session.get_mut(sid) {
            if !q.is_empty() {
                q.remove(0);
            }
        }
        host.hold_compact_flush(sid);
        host.begin_compact_start(sid);
        match host.compact_session_api(sid, item.instruction.as_deref()) {
            Ok(res) => {
                if res.accepted_as.as_deref() == Some("queue") {
                    host.settle_compact_start(sid);
                    host.set_pending_compaction(sid, res.prompt_id.as_deref(), item.instruction.as_deref());
                } else {
                    host.hold_compact_start_grace(sid);
                }
            }
            Err(err) => {
                host.settle_compact_start(sid);
                if !host.release_compact_flush(sid) {
                    return;
                }
                let retries = item.compact_retries + 1;
                if retries >= MAX_QUEUE_FLUSH_FAILURES_PIPELINE {
                    host.push_operation_failure("compact", Some(sid), &err.message);
                    self.flush_queue_head(host, sid);
                    return;
                }
                let mut next = item.clone();
                next.compact_retries = retries;
                self.queued_by_session.entry(sid.to_string()).or_default().insert(0, next);
            }
        }
    }

    pub fn flush_queue_head(&mut self, host: &mut dyn PromptPipelineHost, sid: &str) {
        if self.queue_held_for(host, sid, false)
            || host.is_steer_in_flight(sid)
            || host.is_compact_flush_held(sid)
        {
            return;
        }
        let Some(next) = self.queued_by_session.get(sid).and_then(|q| q.first()).cloned() else {
            return;
        };
        if next.kind.as_deref() == Some("compact") {
            self.flush_compact_head(host, sid, &next);
            return;
        }
        if let Some(fail) = self.queue_failures.get(sid) {
            if fail.key == next.id && fail.count >= MAX_QUEUE_FLUSH_FAILURES_PIPELINE {
                return;
            }
        }
        if let Some(q) = self.queued_by_session.get_mut(sid) {
            q.remove(0);
        }
        let env = self.queued_prompt_envelope(&next);
        let outcome = self.submit_prompt_internal(
            host,
            sid,
            &env,
            &PipelineSubmitOpts {
                delivery: Some("queue".to_string()),
                edit_text: next.edit_text.clone(),
                ..PipelineSubmitOpts::default()
            },
        );
        if outcome != PipelineSendOutcome::Rejected {
            self.queue_failures.remove(sid);
            return;
        }
        if self.session_of(host, sid).is_none() {
            self.queue_failures.remove(sid);
            return;
        }
        let count = match self.queue_failures.get(sid) {
            Some(prev) if prev.key == next.id => prev.count + 1,
            _ => 1,
        };
        self.queue_failures.insert(
            sid.to_string(),
            PipelineQueueFailure {
                key: next.id.clone(),
                count,
            },
        );
        self.queued_by_session.entry(sid.to_string()).or_default().insert(0, next);
    }

    pub fn resume_after_compaction(&mut self, host: &mut dyn PromptPipelineHost, sid: &str) {
        let _ = host.release_compact_flush(sid);
        if host.is_steer_in_flight(sid)
            || host.in_flight(sid)
            || host.is_main_turn_running(sid)
            || host.has_unechoed_prompt(sid)
        {
            return;
        }
        self.flush_queue_head(host, sid);
    }

    pub fn resume_after_exhausted_head_changed(
        &mut self,
        host: &mut dyn PromptPipelineHost,
        sid: &str,
        previous_head_id: Option<&str>,
        next_head_id: Option<&str>,
    ) {
        let Some(prev) = previous_head_id else {
            return;
        };
        if previous_head_id == next_head_id {
            return;
        }
        let exhausted = self
            .queue_failures
            .get(sid)
            .is_some_and(|f| f.key == prev && f.count >= MAX_QUEUE_FLUSH_FAILURES_PIPELINE);
        if exhausted {
            self.queue_failures.remove(sid);
            self.resume_queue_if_idle(host, sid);
        }
    }

    pub fn abort_current_prompt(&mut self, host: &mut dyn PromptPipelineHost) -> bool {
        let Some(sid) = host.active_session_id() else {
            return false;
        };
        if self.session_of(host, &sid).is_some_and(|s| {
            s.worktree_setup
                .as_ref()
                .and_then(|st| st.status.as_deref())
                == Some("running")
        }) {
            return self.run_session_worktree_action(host, &sid, "cancel");
        }
        if let Some(pid) = host.prompt_id_to_abort(&sid) {
            if let Some(stopped) = self.unsent_stopped.get_mut(&pid) {
                *stopped = true;
            } else {
                match host.abort_prompt_api(&sid, &pid) {
                    Ok(true) => {}
                    Ok(false) => return false,
                    Err(err) => {
                        if err.code != Some(PROMPT_NOT_FOUND_CODE) {
                            host.push_operation_failure("abortCurrentPrompt", Some(&sid), &err.message);
                        }
                        return false;
                    }
                }
            }
            host.remove_optimistic_by_prompt_id(&sid, &pid);
            self.resume_queue_if_idle(host, &sid);
            return true;
        }
        if !self.main_busy(host, &sid) {
            return false;
        }
        match host.cancel_session_api(&sid) {
            Ok(cancelled) => cancelled,
            Err(err) => {
                host.push_operation_failure("abortCurrentPrompt", Some(&sid), &err.message);
                false
            }
        }
    }

    pub fn cancel_scheduled_compaction(&self, host: &mut dyn PromptPipelineHost, target_sid: Option<&str>) -> bool {
        let active = host.active_session_id();
        let Some(sid) = target_sid.or(active.as_deref()) else {
            return false;
        };
        let Some(pid) = host.pending_compaction_prompt_id(sid) else {
            return false;
        };
        match host.abort_prompt_api(sid, &pid) {
            Ok(aborted) => {
                if aborted {
                    host.set_pending_compaction(sid, None, None);
                }
                aborted
            }
            Err(err) => {
                if err.code == Some(PROMPT_NOT_FOUND_CODE) {
                    host.set_pending_compaction(sid, None, None);
                } else {
                    host.push_operation_failure("cancelScheduledCompaction", Some(sid), &err.message);
                }
                false
            }
        }
    }

    pub fn continue_session(&mut self, host: &mut dyn PromptPipelineHost, target_sid: Option<&str>) -> PipelineSendOutcome {
        let active = host.active_session_id();
        let Some(sid) = target_sid.or(active.as_deref()) else {
            return PipelineSendOutcome::Noop;
        };
        if self.main_busy(host, sid) || self.prompt_backlog(host, sid, false) != PipelineBacklog::Clear {
            return PipelineSendOutcome::Noop;
        }
        let gen = self.begin_submit_flight(host, sid);
        let outcome = if !self.commit_armed_plan_mode(host, sid) || !self.settle_session_settings(host, sid) {
            PipelineSendOutcome::Rejected
        } else if host.session_teardown_gen(sid) != gen {
            PipelineSendOutcome::Rejected
        } else {
            match host.continue_session_api(sid) {
                Ok(()) => {
                    if !host.is_main_turn_running(sid) {
                        host.begin_continue_turn_start(sid);
                    }
                    PipelineSendOutcome::Ok
                }
                Err(err) => {
                    if !err.is_occupied {
                        host.push_send_failure("continueSession", sid, &err.message);
                    }
                    PipelineSendOutcome::Rejected
                }
            }
        };
        self.end_submit_flight(host, sid);
        outcome
    }

    pub fn send_tower_prompt(&mut self, host: &mut dyn PromptPipelineHost, text: &str, edit_text: Option<&str>) {
        let env = self.create_prompt_envelope(text, None, Vec::new(), Vec::new());
        let Some(sid) = host.active_session_id() else {
            if let Some(ws_id) = host.active_workspace_id() {
                let _ = self.start_session_and_send_prompt(host, &ws_id, &env);
            }
            return;
        };
        let busy = !host.is_activity_idle() || host.in_flight(&sid);
        if busy && host.tower_mode_enabled(&sid) {
            let _ = self.steer_prompt(host, &env, edit_text, None);
        } else {
            let _ = self.send_prompt(host, &env, edit_text, false, false);
        }
    }

    pub fn unqueue(&mut self, host: &mut dyn PromptPipelineHost, id: &str) -> bool {
        let Some(sid) = host.active_session_id() else {
            return false;
        };
        let Some(item) = self.queue_target(host, &sid, id) else {
            return false;
        };
        if !item.is_server {
            let idx = item.index.unwrap_or(0);
            let prev_head = self.queued_by_session.get(&sid).and_then(|q| q.first()).map(|e| e.id.clone());
            let removed = self.queued_by_session.get_mut(&sid).and_then(|q| {
                if idx < q.len() {
                    Some(q.remove(idx))
                } else {
                    None
                }
            });
            let next_head = self.queued_by_session.get(&sid).and_then(|q| q.first()).map(|e| e.id.clone());
            if removed.is_some() {
                self.resume_after_exhausted_head_changed(host, &sid, prev_head.as_deref(), next_head.as_deref());
                return true;
            }
            return false;
        }
        self.pending_queue_actions.insert(item.key.clone());
        let res = host.abort_queued_prompt_api(&sid, &item.id);
        self.pending_queue_actions.remove(&item.key);
        match res {
            Ok(aborted) => {
                if aborted {
                    self.discard_queued_prompt(host, &sid, &item.id);
                }
                aborted
            }
            Err(err) => {
                if err.code == Some(PROMPT_NOT_FOUND_CODE) && self.queued_on_server(host, &sid, &item.id) {
                    self.discard_queued_prompt(host, &sid, &item.id);
                } else if err.code != Some(PROMPT_NOT_FOUND_CODE) {
                    host.push_operation_failure("unqueue", Some(&sid), &err.message);
                }
                false
            }
        }
    }

    pub fn reorder_queue(&mut self, host: &mut dyn PromptPipelineHost, from: &str, to: Option<&str>) {
        let Some(sid) = host.active_session_id() else {
            return;
        };
        if to == Some(from) {
            return;
        }
        let Some(item) = self.queue_target(host, &sid, from) else {
            return;
        };
        let before = to.and_then(|t| self.queue_target(host, &sid, t));
        if to.is_some() && before.as_ref().map(|b| b.is_server) != Some(item.is_server) {
            return;
        }
        if !item.is_server {
            let prev_head = self.queued_by_session.get(&sid).and_then(|q| q.first()).map(|e| e.id.clone());
            if let Some(q) = self.queued_by_session.get_mut(&sid) {
                let from_idx = item.index.unwrap_or(0);
                let target_idx = before.and_then(|b| b.index).unwrap_or(q.len());
                let to_idx = if from_idx < target_idx {
                    target_idx.saturating_sub(1)
                } else {
                    target_idx
                };
                if from_idx < q.len() {
                    let entry = q.remove(from_idx);
                    let dest = to_idx.min(q.len());
                    q.insert(dest, entry);
                }
            }
            let next_head = self.queued_by_session.get(&sid).and_then(|q| q.first()).map(|e| e.id.clone());
            self.resume_after_exhausted_head_changed(host, &sid, prev_head.as_deref(), next_head.as_deref());
            return;
        }
        if !host.begin_server_queue_move(&sid, from, to) {
            return;
        }
        let accepted = match host.move_queued_prompt_api(&sid, from, to) {
            Ok(()) => true,
            Err(err) => {
                if err.code != Some(PROMPT_NOT_FOUND_CODE) {
                    host.push_operation_failure("reorderQueue", Some(&sid), &err.message);
                }
                false
            }
        };
        host.finish_server_queue_move(&sid, from, to, accepted);
    }
}

pub fn build_prompt_pipeline(modern: bool) -> PromptPipelineController {
    PromptPipelineController::new(modern)
}

pub fn use_prompt_pipeline() -> PromptPipelineController {
    build_prompt_pipeline(false)
}

pub fn create_prompt_pipeline() -> PromptPipelineController {
    build_prompt_pipeline(true)
}

pub fn same_setup(a: Option<(&str, &str)>, b: Option<(&str, &str)>) -> bool {
    a == b
}

pub fn current(session_gen_at_entry: u64, current_gen: u64) -> bool {
    current_gen == session_gen_at_entry
}

pub fn optimistic<'a>(messages: &'a [Value], temp_id: &str) -> Option<&'a Value> {
    messages
        .iter()
        .find(|m| m.get("id").and_then(Value::as_str) == Some(temp_id))
}

pub fn note_answered(metadata: &mut serde_json::Map<String, Value>) {
    metadata.remove("kimiWeb.unanswered");
    metadata.remove("kimiWeb.missingFromQueue");
}

pub fn mark_delivery(steered: bool) -> Value {
    if steered {
        json!({
            "kimiWeb.steered": true,
            "kimiWeb.steerPhase": "sending",
        })
    } else {
        json!({
            "kimiWeb.steered": Value::Null,
            "kimiWeb.steerPhase": Value::Null,
        })
    }
}

pub fn attempt<T>(
    session_gen_at_entry: u64,
    current_gen: u64,
    stopped: bool,
    run: impl FnOnce() -> T,
) -> Option<T> {
    if current_gen != session_gen_at_entry || stopped {
        return None;
    }
    Some(run())
}

pub fn would_steer_prompt(
    delivery: &str,
    busy: bool,
    has_queue: bool,
    is_compacting: bool,
) -> bool {
    delivery == "steer" && busy && !has_queue && !is_compacting
}

pub fn rollback(messages: &mut Vec<Value>, temp_id: &str) -> Option<Value> {
    let pos = messages
        .iter()
        .position(|m| m.get("id").and_then(Value::as_str) == Some(temp_id))?;
    Some(messages.remove(pos))
}

pub fn pipeline_snapshot_for_text(value: Option<&Value>, text: &str) -> Result<Option<crate::packages::app_composer::src::model::snapshot::ComposerDocumentSnapshot>, String> {
    use crate::packages::app_composer::src::model::snapshot::{parse_composer_snapshot, create_composer_snapshot, ComposerBrowserInput};
    let Some(value) = value else { return Ok(None); };
    let snapshot = parse_composer_snapshot(value).ok_or("Invalid composer snapshot")?;
    let doc = crate::packages::app_composer::src::runtime::createEditor::text_to_doc_node(text, &snapshot.attachments);
    let browser = ComposerBrowserInput { references: snapshot.browserReferences, captures: snapshot.browserCaptures };
    Ok(Some(create_composer_snapshot(&doc, &snapshot.attachments, &snapshot.attachmentOrder, Some(&browser))))
}

pub fn prepare_pipeline_prompt(prompt: &PipelinePromptEnvelope) -> Result<(Vec<Value>, Option<Value>), String> {
    use super::attachments_to_content::{PromptAttachment, SkillAttachmentContent, SkillAttachmentSource};
    use crate::packages::app_client::src::lib::browserReferenceSubmission::{build_prompt_content, build_prompt_metadata};
    let snapshot = pipeline_snapshot_for_text(prompt.snapshot.as_ref(), &prompt.text)?;
    let attachments = prompt.attachments.iter().map(|value| {
        let file_id = value.get("fileId").and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or("Attachment requires fileId")?;
        Ok(PromptAttachment { file_id: file_id.into(), client_id: value.get("clientId").and_then(Value::as_str).map(str::to_string),
            kind: value.get("kind").and_then(Value::as_str).unwrap_or("file").into(),
            session_id: value.get("sessionId").and_then(Value::as_str).map(str::to_string),
            name: value.get("name").and_then(Value::as_str).map(str::to_string),
            media_type: value.get("mediaType").and_then(Value::as_str).map(str::to_string),
            size: value.get("size").and_then(Value::as_f64), media_ordinal: value.get("mediaOrdinal").and_then(Value::as_i64) })
    }).collect::<Result<Vec<_>, String>>()?;
    let source = |source: SkillAttachmentSource| match source {
        SkillAttachmentSource::File { file_id } => json!({ "kind": "file", "fileId": file_id }),
        SkillAttachmentSource::SessionMedia { file_id } => json!({ "kind": "sessionMedia", "fileId": file_id }),
    };
    let content = build_prompt_content(snapshot.as_ref(), &prompt.text, &attachments)?.into_iter().map(|part| match part {
        SkillAttachmentContent::Text { text } => json!({ "type": "text", "text": text }),
        SkillAttachmentContent::Image { source: image, name } => json!({ "type": "image", "source": source(image), "name": name }),
        SkillAttachmentContent::Video { source: video, name } => json!({ "type": "video", "source": source(video), "name": name }),
        SkillAttachmentContent::File { file_id, name, media_type, size } => json!({ "type": "file", "fileId": file_id, "name": name, "mediaType": media_type, "size": size }),
    }).collect();
    Ok((content, build_prompt_metadata(snapshot.as_ref())))
}

pub fn app_session_from_value(mut value: Value) -> Result<crate::packages::app_core::src::api::types::AppSession, String> {
    fn default_null_fields(value: &mut Value) {
        let Some(object) = value.as_object_mut() else { return; };
        object.retain(|_, value| !value.is_null());
        for field in ["usage", "externalOwner", "worktree", "base", "setup", "request", "failure", "heldPrompt", "skill"] {
            if let Some(value) = object.get_mut(field) { default_null_fields(value); }
        }
        for field in ["steps", "skills"] {
            if let Some(values) = object.get_mut(field).and_then(Value::as_array_mut) {
                for value in values { default_null_fields(value); }
            }
        }
    }
    default_null_fields(&mut value);
    let session: crate::packages::app_core::src::api::types::AppSession = serde_json::from_value(value).map_err(|error| format!("Invalid app session: {error}"))?;
    if session.id.is_empty() { return Err("App session requires id".into()); }
    Ok(session)
}

pub fn pipeline_session(session: &crate::packages::app_core::src::api::types::AppSession) -> PipelineSession {
    let setup = &session.worktree.setup;
    let status = setup.status.as_str().unwrap_or("");
    let held = &session.worktree.heldPrompt;
    PipelineSession { id: session.id.clone(), cwd: session.cwd.clone(), model: session.model.clone(),
        workspace_id: (!session.workspaceId.is_empty()).then(|| session.workspaceId.clone()), has_worktree: !session.worktree.path.is_empty(),
        worktree_setup: (!status.is_empty()).then(|| PipelineWorktreeSetup { purpose: Some(setup.purpose.clone()), started_at: Some(setup.startedAt.clone()), status: Some(status.into()) }),
        worktree_holds_prompts: !status.is_empty() && !matches!(status, "ready" | "local"),
        worktree_blocks_send: session.worktree.missing && matches!(status, "ready" | "local" | ""),
        held_prompt: (!held.promptId.is_empty()).then(|| PipelineHeldPrompt { prompt_id: held.promptId.clone(), kind: held.kind.clone(), content: held.content.clone(),
            skills: held.skills.iter().map(|skill| PipelineSkillActivation { name: skill.name.clone(), path: (!skill.path.is_empty()).then(|| skill.path.clone()), args: (!skill.args.is_empty()).then(|| skill.args.clone()) }).collect(),
            skill: (!held.skill.name.is_empty()).then(|| PipelineSkillActivation { name: held.skill.name.clone(), path: Some(held.skill.path.clone()), args: Some(held.skill.args.clone()) }),
            metadata: (!held.metadata.is_null()).then(|| held.metadata.clone()), failure_msg: held.failure.get("message").or_else(|| held.failure.get("msg")).and_then(Value::as_str).map(str::to_string) }) }
}

#[derive(Default)]
pub struct DesktopPipelineState {
    pub running: std::collections::HashMap<String, bool>,
    pub wait_for: std::collections::HashSet<String>,
    pub compacting: std::collections::HashSet<String>,
    pub conversations: std::collections::HashMap<String, Value>,
    pub closed_side_chats: std::collections::HashSet<(String, String)>,
    pub failures: std::collections::HashMap<String, String>,
    pub last_submit: std::collections::HashMap<String, PipelineSubmitResult>,
}

pub struct DesktopPromptPipelineHost {
    pub api: std::sync::Arc<dyn super::deps::KimiWebApi>,
    pub routing: std::sync::Arc<dyn super::deps::HostRoutingControls + Send + Sync>,
    pub alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub state: std::sync::Arc<std::sync::Mutex<DesktopPipelineState>>,
    pub commands: DesktopCommandSender,
    pub target_session: Option<String>,
    pub target_workspace: Option<String>,
    pub model: Option<String>,
    pub create_options: Value,
    pub submit_options: Value,
    pub next_prompt: Option<String>,
    moves: std::collections::HashMap<String, Vec<Value>>,
    worktree_replies: std::collections::HashMap<String, crate::packages::app_core::src::api::types::AppSession>,
}

impl DesktopPromptPipelineHost {
    pub fn new(api: std::sync::Arc<dyn super::deps::KimiWebApi>, routing: std::sync::Arc<dyn super::deps::HostRoutingControls + Send + Sync>,
        alive: std::sync::Arc<std::sync::atomic::AtomicBool>, state: std::sync::Arc<std::sync::Mutex<DesktopPipelineState>>, commands: DesktopCommandSender) -> Self {
        Self { api, routing, alive, state, commands, target_session: None, target_workspace: None, model: None, create_options: json!({}), submit_options: json!({}), next_prompt: None, moves: Default::default(), worktree_replies: Default::default() }
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, PipelineError> {
        if !self.alive.load(std::sync::atomic::Ordering::Acquire) { return Err(pipeline_error("client runtime disposed".into())); }
        let result = self.api.call(method, &params).map_err(pipeline_error);
        if !self.alive.load(std::sync::atomic::Ordering::Acquire) { return Err(pipeline_error("client runtime disposed".into())); }
        result
    }

    fn submit(&mut self, method: &str, sid: &str, prompt_id: &str, content: &[Value], delivery: &str, skills: &[PipelineSkillActivation], metadata: Option<&Value>) -> Result<PipelineSubmitResult, PipelineError> {
        let session = crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.into_iter().find(|session| session.id == sid);
        let owner = session.as_ref().map(|session| session.hostId.as_str()).unwrap_or("");
        if self.submit_options.get("attachmentHosts").and_then(Value::as_array).into_iter().flatten().any(|host| host.as_str().unwrap_or("") != owner) {
            return Err(pipeline_error("attachment owner does not match the prompt session".into()));
        }
        let mut content = content.to_vec();
        for part in &mut content {
            if part.get("type").and_then(Value::as_str) == Some("text") {
                let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                if text.contains("kimi-code://session") { part["text"] = self.call("resolveSessionReferences", json!([text]))?; }
            }
        }
        let mut input = self.submit_options.clone();
        if let Some(object) = input.as_object_mut() { object.remove("attachmentHosts"); }
        input["promptId"] = json!(prompt_id);
        input["content"] = json!(content);
        input["delivery"] = json!(delivery);
        if let Some(metadata) = metadata { input["metadata"] = metadata.clone(); }
        if !skills.is_empty() {
            input["skills"] = json!(skills.iter().map(|skill| {
                let mut value = json!({ "name": skill.name });
                if let Some(path) = &skill.path { value["path"] = json!(path); }
                if let Some(args) = &skill.args { value["args"] = json!(args); }
                value
            }).collect::<Vec<_>>());
        }
        let value = self.call(method, json!([sid, input]))?;
        let result = PipelineSubmitResult { status: value.get("status").and_then(Value::as_str).unwrap_or("").into(),
            accepted_as: value.get("acceptedAs").and_then(Value::as_str).map(str::to_string), aborted: value.get("aborted").and_then(Value::as_bool).unwrap_or(false),
            prompt_id: value.get("promptId").and_then(Value::as_str).map(str::to_string).or_else(|| Some(prompt_id.into())) };
        if result.status.is_empty() { return Err(pipeline_error("submitPrompt: missing status".into())); }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.last_submit.insert(sid.into(), result.clone());
        if result.status != "failed" && !result.aborted && result.accepted_as.as_deref() != Some("queue") { state.running.insert(sid.into(), true); }
        Ok(result)
    }
}

pub fn pipeline_error(message: String) -> PipelineError {
    let code = message.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok());
    PipelineError { is_occupied: code == Some(40901), is_abort: message.contains("cancelled") || message.contains("disposed"), code, message }
}

fn optimistic_to_value(message: &PipelineOptimisticMessage) -> Value {
    json!({ "id": message.id, "sessionId": message.session_id, "content": message.content, "metadata": message.metadata,
        "skills": message.skills.iter().map(|skill| json!({ "name": skill.name, "path": skill.path, "args": skill.args })).collect::<Vec<_>>() })
}

fn optimistic_from_value(sid: &str, value: Value) -> PipelineOptimisticMessage {
    PipelineOptimisticMessage { id: value.get("id").and_then(Value::as_str).unwrap_or("").into(), session_id: sid.into(),
        content: value.get("content").and_then(Value::as_array).cloned().unwrap_or_default(),
        metadata: value.get("metadata").and_then(Value::as_object).cloned().unwrap_or_default(),
        skills: value.get("skills").and_then(Value::as_array).into_iter().flatten().map(|skill| PipelineSkillActivation {
            name: skill.get("name").and_then(Value::as_str).unwrap_or("").into(), path: skill.get("path").and_then(Value::as_str).map(str::to_string), args: skill.get("args").and_then(Value::as_str).map(str::to_string) }).collect() }
}

impl PromptPipelineHost for DesktopPromptPipelineHost {
    fn active_session_id(&self) -> Option<String> { self.target_session.clone() }
    fn active_workspace_id(&self) -> Option<String> { self.target_workspace.clone() }
    fn session_of(&self, sid: &str) -> Option<PipelineSession> {
        crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.iter().find(|session| session.id == sid).map(pipeline_session)
    }
    fn workspace_of(&self, wid: &str) -> Option<PipelineWorkspace> {
        crate::packages::app_client::src::stores::workspaces::workspacesStore().mergedWorkspaces().into_iter().find(|workspace| workspace.id == wid)
            .map(|workspace| PipelineWorkspace { id: workspace.id, root: workspace.root, host_id: (!workspace.hostId.is_empty()).then_some(workspace.hostId) })
    }
    fn is_activity_idle(&self) -> bool { self.target_session.as_deref().is_none_or(|sid| !self.is_main_turn_running(sid)) }
    fn is_main_turn_running(&self, sid: &str) -> bool {
        self.state.lock().unwrap_or_else(|error| error.into_inner()).running.get(sid).copied()
            .unwrap_or_else(|| crate::packages::app_client::src::stores::sessions::sessions_store_snapshot().sessions.iter().any(|session| session.id == sid && session.busy))
    }
    fn has_unechoed_prompt(&self, sid: &str) -> bool {
        let prompt = crate::packages::app_client::src::stores::prompt::shared_prompt_store();
        let messages = prompt.lock().unwrap_or_else(|error| error.into_inner()).optimistic_messages_by_session.get(sid).cloned().unwrap_or_default();
        messages.iter().any(|message| message.get("metadata").and_then(|metadata| metadata.get("kimiWeb.unanswered")).and_then(Value::as_bool) == Some(true))
    }
    fn transcript_has_prompt(&self, sid: &str, prompt_id: &str) -> bool {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.conversations.get(sid).and_then(|page| page.get("turns")).and_then(Value::as_array)
            .is_some_and(|turns| crate::packages::app_client::src::composables::useOptimisticPrompts::find_prompt_turn(turns, prompt_id).is_some())
    }
    fn is_compacting(&self, sid: &str) -> bool { self.state.lock().unwrap_or_else(|error| error.into_inner()).compacting.contains(sid) }
    fn is_queue_held_external(&self, sid: &str) -> bool {
        crate::packages::app_client::src::stores::session_runtime::session_runtime_store().lock().unwrap_or_else(|error| error.into_inner()).peek_runtime(sid).is_some_and(|runtime| runtime.pending_model.is_some())
    }
    fn is_main_wait_for_waiting(&self, sid: &str) -> bool { self.state.lock().unwrap_or_else(|error| error.into_inner()).wait_for.contains(sid) }
    fn prompt_id_to_abort(&self, sid: &str) -> Option<String> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.conversations.get(sid)?.get("turns")?.as_array()?.last()?.get("items")?.as_array()?.iter()
            .find(|item| item.get("type").and_then(Value::as_str) == Some("user_message") && item.get("placement").and_then(Value::as_str) == Some("opener"))?
            .get("prompt_ids")?.as_array()?.first()?.as_str().map(str::to_string)
    }
    fn tower_mode_enabled(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::mode::modeStore().snapshot().towerMode(Some(sid)) }
    fn plan_armed(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::mode::modeStore().snapshot().planArmed(Some(sid)) }
    fn set_plan_armed(&mut self, sid: &str, value: bool) { crate::packages::app_client::src::stores::mode::modeStore().set_pipeline_flag(sid, "planArmed", value); }
    fn plan_mode(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::mode::modeStore().snapshot().planMode(Some(sid)) }
    fn set_plan_mode(&mut self, sid: &str, value: bool) { crate::packages::app_client::src::stores::mode::modeStore().set_pipeline_flag(sid, "planMode", value); }
    fn set_tower_mode(&mut self, sid: &str, value: bool) { crate::packages::app_client::src::stores::mode::modeStore().set_pipeline_flag(sid, "towerMode", value); }
    fn goal_mode(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::mode::modeStore().snapshot().goalMode(Some(sid)) }
    fn set_goal_mode(&mut self, sid: &str, value: bool) { crate::packages::app_client::src::stores::mode::modeStore().set_pipeline_flag(sid, "goalMode", value); }
    fn pending_compaction_prompt_id(&self, sid: &str) -> Option<String> {
        crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).pending_compaction_by_session.get(sid)?.get("promptId")?.as_str().map(str::to_string)
    }
    fn set_pending_compaction(&mut self, sid: &str, prompt_id: Option<&str>, instruction: Option<&str>) {
        crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).set_pending_compaction(sid, prompt_id.map(|id| json!({ "promptId": id, "instruction": instruction })));
    }
    fn auto_compacted_at(&self, sid: &str) -> Option<i64> { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).auto_compacted_at(sid).map(|time| time as i64) }
    fn session_teardown_gen(&self, sid: &str) -> u64 { crate::packages::app_client::src::stores::permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).session_teardown_gen_for(sid) }
    fn note_submit_prep_start(&mut self, sid: &str) { crate::packages::app_client::src::stores::permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).note_submit_prep_start(sid); }
    fn note_submit_prep_end(&mut self, sid: &str) { crate::packages::app_client::src::stores::permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).note_submit_prep_end(sid); }
    fn profile_write_pending(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::permissions::permissions_store().lock().unwrap_or_else(|error| error.into_inner()).submit_prep_in_flight.get(sid).copied().unwrap_or(0) > 0 }
    fn in_flight(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).in_flight_by_session.get(sid).copied().unwrap_or(false) }
    fn set_in_flight(&mut self, sid: &str, active: bool) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).set_in_flight(sid, active); }
    fn is_continue_turn_starting(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).is_continue_turn_starting(sid, self.now_ms() as u64) }
    fn begin_continue_turn_start(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).begin_continue_turn_start(sid, self.now_ms() as u64); }
    fn is_compact_flush_held(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).is_compact_flush_held(sid) }
    fn hold_compact_flush(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).hold_compact_flush(sid); }
    fn release_compact_flush(&mut self, sid: &str) -> bool { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).release_compact_flush(sid) }
    fn begin_compact_start(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).begin_compact_start(sid); }
    fn settle_compact_start(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).settle_compact_start(sid); }
    fn hold_compact_start_grace(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).hold_compact_start_grace(sid, self.now_ms() as u64); }
    fn is_steer_in_flight(&self, sid: &str) -> bool { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).is_steer_in_flight(sid) }
    fn note_steer_start(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).note_steer_start(sid); }
    fn note_steer_settled(&mut self, sid: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).note_steer_settled(sid); }
    fn server_queue_ids(&self, sid: &str) -> Vec<String> { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).queue_by_session.get(sid).into_iter().flatten().filter_map(|entry| entry.get("promptId").and_then(Value::as_str).map(str::to_string)).collect() }
    fn drop_server_queue_entry(&mut self, sid: &str, prompt_id: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).drop_queue_entry(sid, prompt_id); }
    fn begin_server_queue_move(&mut self, sid: &str, from: &str, to: Option<&str>) -> bool {
        let store = crate::packages::app_client::src::stores::prompt::shared_prompt_store();
        let mut store = store.lock().unwrap_or_else(|error| error.into_inner());
        let shown = store.queue_by_session.get(sid).cloned().unwrap_or_default();
        let Some(next) = crate::packages::app_client::src::stores::prompt::begin_queue_move(&shown, from, to) else { return false; };
        self.moves.insert(sid.into(), shown);
        store.show_queue(sid, next);
        true
    }
    fn finish_server_queue_move(&mut self, sid: &str, from: &str, to: Option<&str>, accepted: bool) {
        if let Some(previous) = self.moves.remove(sid) {
            let store = crate::packages::app_client::src::stores::prompt::shared_prompt_store();
            let mut store = store.lock().unwrap_or_else(|error| error.into_inner());
            if accepted { store.confirm_queue_move(sid, from, to); }
            else { store.show_queue(sid, previous); }
        }
    }
    fn try_begin_starting_first_prompt(&mut self, ws_id: &str) -> bool { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).try_begin_starting_first_prompt(ws_id) }
    fn end_starting_first_prompt(&mut self, ws_id: &str) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).end_starting_first_prompt(ws_id); }
    fn next_optimistic_msg_id(&mut self) -> String { format!("optimistic-{}", promptId::newPromptId()) }
    fn next_prompt_id(&mut self) -> String { self.next_prompt.take().unwrap_or_else(promptId::newPromptId) }
    fn add_optimistic_message(&mut self, sid: &str, msg: PipelineOptimisticMessage) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).add_optimistic_message(sid, optimistic_to_value(&msg)); }
    fn patch_optimistic_message(&mut self, sid: &str, msg_id: &str, patch: serde_json::Map<String, Value>) {
        let patch = patch.iter().map(|(key, value)| (key.as_str(), (!value.is_null()).then(|| value.clone()))).collect::<Vec<_>>();
        crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).patch_optimistic_message(sid, msg_id, &patch);
    }
    fn remove_optimistic_message(&mut self, sid: &str, msg_id: &str) -> Option<PipelineOptimisticMessage> {
        let store = crate::packages::app_client::src::stores::prompt::shared_prompt_store();
        let mut store = store.lock().unwrap_or_else(|error| error.into_inner());
        let message = store.optimistic_messages_by_session.get(sid)?.iter().find(|message| message.get("id").and_then(Value::as_str) == Some(msg_id))?.clone();
        store.remove_optimistic_message(sid, msg_id);
        Some(optimistic_from_value(sid, message))
    }
    fn remove_optimistic_by_prompt_id(&mut self, sid: &str, prompt_id: &str) {
        let store = crate::packages::app_client::src::stores::prompt::shared_prompt_store();
        let mut store = store.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(messages) = store.optimistic_messages_by_session.get_mut(sid) { messages.retain(|message| crate::packages::app_client::src::composables::useOptimisticPrompts::prompt_id_of(message) != Some(prompt_id)); }
    }
    fn has_optimistic_flag(&self, sid: &str, prompt_id: &str, flag: &str) -> bool {
        crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).optimistic_messages_by_session.get(sid).into_iter().flatten()
            .any(|message| crate::packages::app_client::src::composables::useOptimisticPrompts::prompt_id_of(message) == Some(prompt_id) && message.get("metadata").and_then(|metadata| metadata.get(flag)).and_then(Value::as_bool) == Some(true))
    }
    fn set_held_first_prompt(&mut self, sid: &str, msg: PipelineOptimisticMessage) { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).hold_first_prompt(sid, optimistic_to_value(&msg)); }
    fn held_first_prompt_id(&self, sid: &str) -> Option<String> { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).held_first_prompt_by_session.get(sid)?.get("id")?.as_str().map(str::to_string) }
    fn release_held_first_prompt(&mut self, sid: &str) -> Option<PipelineOptimisticMessage> { crate::packages::app_client::src::stores::prompt::shared_prompt_store().lock().unwrap_or_else(|error| error.into_inner()).release_held_first_prompt(sid).map(|message| optimistic_from_value(sid, message)) }
    fn persist_session_profile(&mut self, sid: &str, patch: &Value, preserve_draft_thinking: bool) -> bool {
        let patch = super::useModelProviderState::PersistSessionProfilePatch { model: patch.get("model").and_then(Value::as_str).map(str::to_string),
            permissionMode: patch.get("permissionMode").and_then(Value::as_str).map(str::to_string), thinking: patch.get("thinking").and_then(Value::as_str).map(str::to_string),
            planMode: patch.get("planMode").and_then(Value::as_bool), specMode: patch.get("specMode").and_then(Value::as_bool),
            swarmMode: patch.get("swarmMode").and_then(Value::as_bool), helloWorldMode: patch.get("helloWorldMode").cloned(), towerMode: patch.get("towerMode").and_then(Value::as_bool),
            towerBase: patch.get("towerBase").and_then(Value::as_str).map(str::to_string), goalObjective: patch.get("goalObjective").and_then(Value::as_str).map(str::to_string),
            goalCompletionCriterion: patch.get("goalCompletionCriterion").and_then(Value::as_str).map(str::to_string), goalControl: patch.get("goalControl").and_then(Value::as_str).map(str::to_string) };
        let live = || self.alive.load(std::sync::atomic::Ordering::Acquire);
        crate::packages::app_client::src::composables::useSessionProfile::use_session_profile().persist_session_profile_on(&patch, sid, preserve_draft_thinking, self.api.clone(), &live)
    }
    fn when_session_profile_settled(&mut self, sid: &str) -> bool {
        crate::packages::app_client::src::composables::useSessionProfile::use_session_profile().when_session_profile_settled_while(sid, &|| self.alive.load(std::sync::atomic::Ordering::Acquire))
    }
    fn create_session_api(&mut self, ws: &PipelineWorkspace, model: Option<&str>, local: bool) -> Result<PipelineSession, PipelineError> {
        let mut input = self.create_options.clone();
        input["workspaceId"] = json!(ws.id); input["cwd"] = json!(ws.root);
        if let Some(model) = model { input["model"] = json!(model); }
        if local { input.as_object_mut().map(|input| input.remove("worktree")); }
        let session = app_session_from_value(self.call("createSession", json!([input]))?).map_err(pipeline_error)?;
        let view = pipeline_session(&session);
        crate::packages::app_client::src::stores::sessions::upsert_session_sorted(session);
        self.target_session = Some(view.id.clone());
        Ok(view)
    }
    fn resolve_send_model(&self, current: Option<&str>, include_draft: bool) -> Option<String> { current.filter(|id| !id.is_empty()).map(str::to_string).or_else(|| include_draft.then(|| self.model.clone()).flatten()).or_else(|| crate::packages::app_client::src::stores::models::models_store().active_default_model()) }
    fn upsert_session_sorted(&mut self, session: &PipelineSession) { crate::packages::app_client::src::stores::sessions::update_session(&session.id, |current| { let mut current = current.clone(); current.cwd = session.cwd.clone(); current.model = session.model.clone(); current }); }
    fn select_session(&mut self, sid: &str, _replace_url: bool) { self.target_session = Some(sid.into()); }
    fn refresh_branches(&mut self, ws_id: &str) { if let Some(workspace) = self.workspace_of(ws_id) { if let Err(error) = self.commands.send(UiCmd::FetchGitBranches(workspace.root)) { self.push_operation_failure("refreshBranches", None, &error.to_string()); } } }
    fn submit_prompt_api(&mut self, sid: &str, prompt_id: &str, content: &[Value], delivery: &str, skills: &[PipelineSkillActivation], metadata: Option<&Value>) -> Result<PipelineSubmitResult, PipelineError> { self.submit("submitPrompt", sid, prompt_id, content, delivery, skills, metadata) }
    fn steer_prompt_api(&mut self, sid: &str, prompt_id: &str, content: &[Value], skills: &[PipelineSkillActivation], metadata: Option<&Value>) -> Result<PipelineSubmitResult, PipelineError> { self.submit("steerPrompt", sid, prompt_id, content, "steer", skills, metadata) }
    fn steer_prompts_api(&mut self, sid: &str, prompt_ids: &[String]) -> Result<PipelineSteerResult, PipelineError> { let value = self.call("steerPrompts", json!([sid, prompt_ids]))?; Ok(PipelineSteerResult { steered: value.get("steered").and_then(Value::as_bool).unwrap_or(false), prompt_ids: value.get("promptIds").and_then(Value::as_array).into_iter().flatten().filter_map(|id| id.as_str().map(str::to_string)).collect() }) }
    fn abort_prompt_api(&mut self, sid: &str, prompt_id: &str) -> Result<bool, PipelineError> { Ok(self.call("abortPrompt", json!([sid, prompt_id]))?.get("aborted").and_then(Value::as_bool).unwrap_or(false)) }
    fn abort_queued_prompt_api(&mut self, sid: &str, prompt_id: &str) -> Result<bool, PipelineError> { Ok(self.call("abortQueuedPrompt", json!([sid, "main", prompt_id]))?.get("aborted").and_then(Value::as_bool).unwrap_or(false)) }
    fn move_queued_prompt_api(&mut self, sid: &str, from: &str, to: Option<&str>) -> Result<(), PipelineError> { self.call("moveQueuedPrompt", json!([sid, "main", from, to])).map(|_| ()) }
    fn cancel_session_api(&mut self, sid: &str) -> Result<bool, PipelineError> { Ok(self.call("cancelSession", json!([sid, { "agentId": "main", "includeBackground": true }]))?.get("cancelled").and_then(Value::as_bool).unwrap_or(false)) }
    fn continue_session_api(&mut self, sid: &str) -> Result<(), PipelineError> { self.call("continueSession", json!([sid])).map(|_| ()) }
    fn compact_session_api(&mut self, sid: &str, instruction: Option<&str>) -> Result<PipelineSubmitResult, PipelineError> { let value = self.call("compactSession", json!([sid, instruction]))?; Ok(PipelineSubmitResult { status: value.get("status").and_then(Value::as_str).unwrap_or("accepted").into(), accepted_as: value.get("acceptedAs").and_then(Value::as_str).map(str::to_string), prompt_id: value.get("promptId").and_then(Value::as_str).map(str::to_string), aborted: false }) }
    fn upload_file_api(&mut self, bytes: &[u8], name: &str, mime: &str, host_id: Option<&str>) -> Result<PipelineUploadResult, PipelineError> {
        if !self.alive.load(std::sync::atomic::Ordering::Acquire) { return Err(pipeline_error("client runtime disposed".into())); }
        let api = self.routing.device_api(host_id).ok_or_else(|| pipeline_error("attachment host unavailable".into()))?;
        let value = api.upload_file(bytes, name, mime).map_err(pipeline_error)?;
        if !self.alive.load(std::sync::atomic::Ordering::Acquire) { return Err(pipeline_error("client runtime disposed".into())); }
        Ok(PipelineUploadResult { file_id: value.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or_else(|| pipeline_error("uploadFile: missing id".into()))?.into(),
            name: value.get("name").and_then(Value::as_str).unwrap_or(name).into(), media_type: value.get("mediaType").and_then(Value::as_str).unwrap_or(mime).into() })
    }
    fn session_worktree_action_api(&mut self, sid: &str, action: &str) -> Result<PipelineSession, PipelineError> {
        let session = app_session_from_value(self.call("sessionWorktreeAction", json!([sid, action, {}]))?).map_err(pipeline_error)?;
        let view = pipeline_session(&session); self.worktree_replies.insert(sid.into(), session); Ok(view)
    }
    fn activate_skill_api(&mut self, sid: &str, skill_name: &str, args: Option<&str>, attachments: &[Value], skill_path: Option<&str>) -> bool {
        match self.call("activateSkill", json!([sid, skill_name, args, attachments, { "skillPath": skill_path }])) {
            Ok(value) => value.get("activated").and_then(Value::as_bool).unwrap_or(false),
            Err(error) => { self.push_operation_failure("activateSkill", Some(sid), &error.message); false }
        }
    }
    fn open_side_chat_on(&mut self, sid: &str, prompt_text: Option<&str>) -> (Option<String>, bool) {
        let result = (|| { let value = self.call("startBtw", json!([sid]))?; let agent = value.get("agentId").and_then(Value::as_str).filter(|agent| !agent.is_empty()).ok_or_else(|| pipeline_error("startBtw: missing agentId".into()))?.to_string();
            let sent = if let Some(text) = prompt_text.filter(|text| !text.is_empty()) { self.call("submitPrompt", json!([sid, { "agentId": agent, "promptId": promptId::newPromptId(), "content": [{ "type": "text", "text": text }] }]))?; true } else { false };
            Ok::<_, PipelineError>((Some(agent), sent)) })();
        match result { Ok(result) => result, Err(error) => { self.push_operation_failure("openSideChat", Some(sid), &error.message); (None, false) } }
    }
    fn push_operation_failure(&mut self, operation: &str, sid: Option<&str>, err: &str) {
        if self.alive.load(std::sync::atomic::Ordering::Acquire) { crate::packages::app_client::src::stores::warnings::push_shared_operation_failure(operation, err, sid); }
        self.state.lock().unwrap_or_else(|error| error.into_inner()).failures.insert(sid.unwrap_or("").into(), err.into());
    }
    fn push_send_failure(&mut self, operation: &str, sid: &str, err: &str) { self.push_operation_failure(operation, Some(sid), err); }
    fn push_info_warning(&mut self, title: &str) { crate::packages::app_client::src::stores::warnings::push_shared_operation_failure("prompt", &super::deps::t(title, None), None); }
    fn update_session_worktree(&mut self, sid: &str, _session: &PipelineSession) {
        if let Some(reply) = self.worktree_replies.remove(sid) {
            crate::packages::app_client::src::stores::sessions::update_session(sid, |current| {
                let mut current = current.clone(); current.worktree = reply.worktree.clone(); current
            });
            crate::packages::app_client::src::stores::models::models_store().invalidate_skills_for_session(sid);
        }
    }
    fn track_session_created(&mut self, is_worktree: bool) { crate::apps::desktop::src::main::diagnostics::track::track_desktop_event("session_create", json!({ "worktree": is_worktree })); }
    fn now_ms(&self) -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as i64).unwrap_or(0) }
}
