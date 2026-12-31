//! Desktop methods ported from renderer/components/chat/GoalQueueManagerDialog.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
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
}

pub fn goal_queue_manager_dialog_el(title: &str, items: &[String], th: Theme) -> Div {
    let mut dialog = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()));
    for item in items {
        dialog = dialog.child(
            div()
                .rounded(px(8.))
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(item.clone()),
        );
    }
    dialog
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoalQueueManagerDialogState {
    pub open: bool,
    pub editing_id: Option<String>,
    pub draft: String,
    pub criterion_draft: String,
}

impl GoalQueueManagerDialogState {
    pub fn start_edit(&mut self, id: &str, objective: &str, completion_criterion: Option<&str>) {
        self.editing_id = Some(id.to_string());
        self.draft = objective.to_string();
        self.criterion_draft = completion_criterion.unwrap_or("").to_string();
    }

    pub fn cancel_edit(&mut self) {
        self.editing_id = None;
        self.draft.clear();
        self.criterion_draft.clear();
    }

    pub fn save_edit(&mut self) -> Option<(String, String, String)> {
        let id = self.editing_id.clone()?;
        let objective = self.draft.trim().to_string();
        if objective.is_empty() {
            return None;
        }
        let criterion = self.criterion_draft.trim().to_string();
        self.cancel_edit();
        Some((id, objective, criterion))
    }

    pub fn close(&mut self) {
        self.open = false;
        self.cancel_edit();
    }
}

impl Desktop {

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
        use crate::packages::app_client::src::composables::useGoalActions::{
            valid_goal_objective, GOAL_OBJECTIVE_MAX_LENGTH,
        };
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let raw = self.goal_input.read(cx).value().to_string();
        let Some(objective) = valid_goal_objective(&raw) else {
            if !raw.trim().is_empty() {
                self.status = format!("目标不能为空且不超过 {GOAL_OBJECTIVE_MAX_LENGTH} 字");
                cx.notify();
            }
            return;
        };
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
