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
        format!("{}-{}", perm_now_ms(), self.local_queue_counter)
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
        let entry = LocalQueuedPrompt {
            id,
            text,
            attachments,
            skills,
            pills,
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
        queue.remove(ix);
        let emptied = queue.is_empty();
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
        if entry.flush_failures >= MAX_LOCAL_QUEUE_FLUSH_FAILURES {
            return;
        }
        self.local_queue_flush_in_flight = Some(entry.id.clone());
        self.local_queue_retry_at = None;
        if self
            .cmd_tx
            .send(UiCmd::FlushLocalQueued(
                entry.id.clone(),
                sid,
                entry.text.clone(),
                entry.attachments.clone(),
                entry.skills.clone(),
                entry.swarm,
                entry.tower,
            ))
            .is_err()
        {
            self.local_queue_flush_in_flight = None;
        }
        cx.notify();
    }

    pub fn settle_local_queue_flush(&mut self, entry_id: &str, sid: &str, ok: bool, err: &str) {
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
