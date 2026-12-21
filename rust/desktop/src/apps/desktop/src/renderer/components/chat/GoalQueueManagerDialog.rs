//! Desktop methods ported from renderer/components/chat/GoalQueueManagerDialog.rs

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

    pub fn goal_judge_line(&self) -> Option<(String, bool)> {
        let judge = self.goal_judge.as_ref()?;
        let phase = judge.get("phase").and_then(Value::as_str).unwrap_or("");
        if phase == "started" {
            let key = if judge.get("path").and_then(Value::as_str) == Some("subagent") {
                "goal.judge_verifying_sub"
            } else {
                "goal.judge_verifying"
            };
            return Some((t(self.locale(), key).to_string(), false));
        }
        if phase == "completed"
            && judge.get("mode").and_then(Value::as_str) == Some("checkin")
            && judge.get("ok").and_then(Value::as_bool) == Some(false)
            && judge.get("impossible").and_then(Value::as_bool) != Some(true)
        {
            let label = t(self.locale(), "goal.judge_rejected");
            let reason = judge
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("");
            let text = if reason.is_empty() {
                label.to_string()
            } else {
                format!("{label}: {reason}")
            };
            return Some((text, true));
        }
        None
    }

    // Rust keeps a single selected session, so the TS per-session maps
    // (goalBySession/inFlightBySession/queuedBySession/promotingBySession)
    // collapse onto the selected-session fields below.
    pub fn goal_is_ready_for_promotion(&self) -> bool {
        if self.selected.is_none() {
            return false;
        }
        match self.goal_status.as_deref() {
            None | Some("complete") => {}
            _ => return false,
        }
        if self.is_running {
            return false;
        }
        self.queued_prompts.is_empty()
    }

    pub fn goal_promote_if_requested(&mut self, cx: &mut Context<Self>) {
        if !self.goal_promotion_requested {
            return;
        }
        if !self.goal_is_ready_for_promotion() {
            return;
        }
        self.goal_promotion_requested = false;
        self.goal_promote(cx);
    }

    pub fn goal_promote(&mut self, cx: &mut Context<Self>) {
        if self.goal_promoting_id.is_some() || self.goal_promote_confirm_id.is_some() {
            return;
        }
        let Some(next) = self.goals.first().cloned() else {
            return;
        };
        if !self.goal_is_ready_for_promotion() {
            return;
        }
        let Some(sid) = self.selected.clone() else {
            return;
        };
        self.goal_promoting_id = Some(next.id.clone());
        // TS confirms the start when the permission mode is undefined or
        // manual; the Rust draft default is manual, so undefined folds in.
        if self.perm_mode.is_empty() || self.perm_mode == "manual" {
            self.goal_promote_confirm_id = Some(next.id.clone());
            cx.notify();
            return;
        }
        self.goal_promote_dispatch(sid, next, cx);
    }

    pub fn goal_promote_dispatch(
        &mut self,
        sid: String,
        next: GoalRow,
        cx: &mut Context<Self>,
    ) {
        let _ = self.cmd_tx.send(UiCmd::GoalQueuePromoteSet(sid, next));
        cx.notify();
    }

    pub fn goal_promote_confirmed(&mut self, cx: &mut Context<Self>) {
        let Some(cid) = self.goal_promote_confirm_id.take() else {
            return;
        };
        if self.goal_promoting_id.as_deref() != Some(cid.as_str()) {
            return;
        }
        let Some(next) = self.goals.iter().find(|g| g.id == cid).cloned() else {
            self.goal_promoting_id = None;
            cx.notify();
            return;
        };
        if !self.goal_is_ready_for_promotion() {
            self.goal_promoting_id = None;
            cx.notify();
            return;
        }
        let Some(sid) = self.selected.clone() else {
            self.goal_promoting_id = None;
            cx.notify();
            return;
        };
        self.goal_promote_dispatch(sid, next, cx);
    }

    pub fn goal_promote_cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.goal_promote_confirm_id = None;
        self.goal_promoting_id = None;
        cx.notify();
    }

    pub fn goal_add(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let objective = self.goal_input.read(cx).value().trim().to_string();
        if objective.is_empty() {
            return;
        }
        self.goal_draft_backup = Some(objective.clone());
        if self
            .cmd_tx
            .send(UiCmd::GoalQueueAdd(sid, objective, None))
            .is_err()
        {
            self.goal_draft_backup = None;
            self.status = "发送失败：后端未连接".into();
            cx.notify();
            return;
        }
        self.goal_clear_pending = true;
        cx.notify();
    }
}
