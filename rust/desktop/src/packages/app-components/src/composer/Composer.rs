//! Desktop methods ported from composer/Composer.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::{HashMap, HashSet};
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
use crate::apps::desktop::src::renderer::lib::composerKeymap::{
    native_composer_input_context, native_composer_key_action, ComposerSendIntent, NativeComposerKeyAction,
    NativeComposerKeyContext,
};

impl Desktop {

    pub fn send_task_text(&mut self, text: String, cx: &mut Context<Self>) {
        if !self.attachment_uploads_ready(cx) {
            self.slash_keep_draft = true;
            return;
        }
        let verdict = self.chat_gate_verdict();
        if verdict != "ok" {
            self.gate_dialog = Some(verdict);
            self.slash_keep_draft = true;
            cx.notify();
            return;
        }
        if !self.gate_submit_for_trust(cx) {
            self.slash_keep_draft = true;
            return;
        }
        let snapshot = match self.native_composer_snapshot(cx) {
            Ok(snapshot) => Some(snapshot.to_json()),
            Err(error) => { self.status = error; self.slash_keep_draft = true; cx.notify(); return; }
        };
        let raw_text = text;
        let text = expand_inline_pills(&raw_text, &self.pending_inline_pills);
        let attachments = self.pending_attachments.clone();
        let skills = self.pending_skills.clone();
        let recovery = OccupiedDraftBackup { text: raw_text, attachments: attachments.clone(), skills: skills.clone(), pills: self.pending_inline_pills.clone(), opt_line: None };
        self.occupied_backup = Some(recovery);
        let was_running = self.is_running;
        let command = match self.selected.clone() {
            Some(id) => UiCmd::SendPrompt(id, text, attachments, skills, self.swarm_on, self.tower_on),
            None => UiCmd::NewSessionWithText(text, attachments, skills, self.swarm_on, self.tower_on, self.new_session_worktree_request()),
        };
        match self.submit_native_prompt(command, snapshot) {
            Ok(()) => {
                self.pending_attachments.clear(); self.pending_skills.clear(); self.pending_inline_pills.clear();
                if self.selected.is_some() { self.is_running = true; } else { self.starting = true; }
                self.browser_annotation_sync_markers(cx);
            }
            Err(error) => { self.is_running = was_running; self.status = error; self.slash_keep_draft = true; }
        }
        cx.notify();
    }

    pub fn cancel_active_prediction(&mut self, reason: &str) {
        self.prediction_accept_pending = false;
        if let (Some(pid), Some(sid)) = (
            self.active_prediction_id.take(),
            self.active_prediction_session.take(),
        ) {
            let _ = self
                .cmd_tx
                .send(UiCmd::CancelPrediction(sid, pid, reason.to_string()));
        }
        self.prediction = None;
    }

    pub fn prompt_prediction_enabled(&self) -> bool {
        self.meta_info
            .as_ref()
            .and_then(|m| m.get("experimental_features"))
            .and_then(Value::as_array)
            .and_then(|feats| {
                feats
                    .iter()
                    .find(|f| f.get("id").and_then(Value::as_str) == Some("prompt_prediction"))
            })
            .and_then(|f| f.get("enabled").and_then(Value::as_bool))
            .unwrap_or(false)
    }

    pub fn prediction_input_empty(&self, cx: &mut Context<Self>) -> bool {
        self.input.read(cx).value().trim().is_empty() && self.pending_attachments.is_empty()
    }

    pub fn can_use_prompt_prediction(&self, cx: &mut Context<Self>) -> bool {
        self.prompt_prediction_enabled()
            && self.selected.is_some()
            && self.view_agent == "main"
            && !self.current_plan_mode()
            && !self.goal_armed
            && self.pending.is_none()
            && self.queued_prompts.is_empty()
            && !self.has_local_queue_for_selected()
            && !self.is_running
            && self.prediction_input_empty(cx)
    }

    pub fn push_input_history(&mut self, text: &str) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        if self.input_history.last().map(|x| x.as_str()) != Some(t) {
            self.input_history.push(t.to_string());
            if self.input_history.len() > 100 {
                self.input_history.remove(0);
            }
        }
        self.input_history_idx = None;
        self.input_history_draft = None;
    }

    pub fn optimize_draft(&mut self, id: String, text: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(id.as_str()) || self.view_agent != "main" {
            return;
        }
        if self.prompt_optimize.open && self.prompt_optimize.phase == "running" {
            return;
        }
        let text = text.trim().to_string();
        if text.is_empty() {
            self.status = t(self.locale(), "commands.optimize.empty").to_string();
            cx.notify();
            return;
        }
        let draft_snapshot = self.input.read(cx).value().to_string();
        if draft_snapshot.split_whitespace().next() == Some("/optimize") {
            self.slash_keep_draft = true;
        }
        let recent: Vec<String> = self
            .lines
            .iter()
            .rev()
            .filter(|l| l.kind == 0 || l.kind == 1)
            .take(6)
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let command = self.prompt_optimize.start(id, text, draft_snapshot, recent, None);
        self.status = t(self.locale(), "commands.optimize.running").to_string();
        if self.cmd_tx.send(command).is_err() {
            self.cancel_prompt_optimization();
            self.status = t(self.locale(), "commands.optimize.noComposer").to_string();
        }
        cx.notify();
    }

    pub fn composer_key_down(
        &mut self,
        event: &KeyDownEvent,
        side_chat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = if side_chat { self.side_input.clone() } else { self.input.clone() };
        let context = NativeComposerKeyContext {
            focused: input.read(cx).focus_handle(cx).is_focused(window)
                && !self.terminal_focused
                && !self.undo_selector_open,
            composing: input.read(cx).is_composing(),
            expanded: !side_chat && self.composer_expanded,
            running_steer: (!side_chat && self.is_running).then_some(self.running_send_steer),
            side_chat,
        };
        let Some(action) = native_composer_key_action(event, context, &self.shortcut_overrides) else {
            return;
        };
        cx.stop_propagation();
        window.prevent_default();
        match action {
            NativeComposerKeyAction::Submit(intent) => {
                if side_chat {
                    self.side_send(cx);
                } else {
                    self.do_send_with_intent(Some(window), intent, cx);
                }
            }
            NativeComposerKeyAction::Newline => {
                input.update(cx, |state, cx| state.replace("\n", window, cx));
                cx.notify();
            }
            NativeComposerKeyAction::Steer => {
                if let (Some(sid), Some(first)) = (self.selected.clone(), self.queued_prompts.first()) {
                    let _ = self.cmd_tx.send(UiCmd::SteerQueued(sid, vec![first.id.clone()]));
                    cx.notify();
                } else {
                    self.do_send_with_intent(Some(window), ComposerSendIntent::Steer, cx);
                }
            }
            NativeComposerKeyAction::Optimize => {
                let draft = input.read(cx).value().trim().to_string();
                if draft.is_empty() {
                    self.status = "草稿为空，无法优化".into();
                } else if let Some(id) = self.selected.clone() {
                    self.optimize_draft(id, draft, cx);
                } else {
                    self.status = t(self.locale(), "status.select_session").to_string();
                }
                cx.notify();
            }
            NativeComposerKeyAction::Swallow => {}
        }
    }

    pub fn do_send(&mut self, cx: &mut Context<Self>) {
        self.do_send_inner(None, cx);
    }

    pub fn do_send_with_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.do_send_inner(Some(window), cx);
    }

    pub fn do_send_inner(&mut self, clear_window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.do_send_with_intent(clear_window, ComposerSendIntent::Current, cx);
    }

    fn do_send_with_intent(
        &mut self,
        mut clear_window: Option<&mut Window>,
        intent: ComposerSendIntent,
        cx: &mut Context<Self>,
    ) {
        self.upload_origin();
        let text = self.input.read(cx).value().to_string();
        let text = text.trim().to_string();
        let inline_refs = crate::packages::app_core::src::client::user_message_text::inlineReferencedIndexes(&text);
        if text.is_empty()
            && self.pending_attachments.is_empty()
            && self.pending_skills.is_empty()
            && self.pending_inline_pills.is_empty()
            && inline_refs.files.is_empty()
            && inline_refs.media.is_empty()
        {
            return;
        }
        if !self.attachment_uploads_ready(cx) { return; }
        if self.mention_query.is_some() {
            let mention_q = self.mention_query.clone().unwrap_or_default();
            let session_cands = self.mention_session_candidates(&mention_q);
            let files_len = self.mention_results.len();
            if self.mention_selected < files_len {
                if let Some(sel) = self.mention_results.get(self.mention_selected).cloned() {
                    let value_now = self.input.read(cx).value().to_string();
                    if let Some((at, _q)) = trailing_mention(&value_now) {
                        let pill = serialize_path_mention(&sel, false);
                        let new_text = format!("{}{pill} ", &value_now[..at]);
                        self.input_refill_pending = Some(new_text);
                        self.mention_query = None;
                        self.mention_results.clear();
                        cx.notify();
                    }
                    return;
                }
            } else if let Some((sid, title)) =
                session_cands.get(self.mention_selected - files_len).cloned()
            {
                let value_now = self.input.read(cx).value().to_string();
                if let Some((at, _q)) = trailing_mention(&value_now) {
                    let pill = format!(
                        "[{}](kimi-code://sessions/{})",
                        escape_link_text(&title),
                        encode_wire_component(&sid)
                    );
                    let new_text = format!("{}{pill} ", &value_now[..at]);
                    self.input_refill_pending = Some(new_text);
                    self.mention_query = None;
                    self.mention_results.clear();
                    cx.notify();
                }
                return;
            }
        }
        let text = if self.slash_open {
            self.slash_selected_text(cx).unwrap_or(text)
        } else {
            text
        };
        if text.starts_with('/') && self.execute_slash(&text, cx) {
            self.slash_open = false;
            self.prediction = None;
            self.push_input_history(&text);
            if self.slash_keep_draft {
                self.slash_keep_draft = false;
            } else if let Some(window) = clear_window.as_deref_mut() {
                let input = self.input.clone();
                input.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
            } else {
                self.clear_input_pending = true;
                self.has_input_text = false;
            }
            cx.notify();
            return;
        }
        if let Some(id) = &self.selected {
            let blocked = self
                .sessions
                .iter()
                .find(|s| &s.id == id)
                .map(|s| s.wt_blocks_send())
                .unwrap_or(false);
            if blocked {
                self.status = t(self.locale(), "wt.row_invalid").to_string();
                cx.notify();
                return;
            }
        }
        if self.ch_bypass_once {
            self.ch_bypass_once = false;
        } else if let Some(sid) = self.selected.clone() {
            if !self.is_running {
                if let Some((idle_secs, tokens)) = self.ch_eval_hint(&sid, true) {
                    self.ch_prompted_activity = self.ch_activity_ms_for(&sid);
                    self.ch_payload = Some((
                        text.clone(),
                        self.pending_attachments.clone(),
                        self.pending_skills.clone(),
                    ));
                    self.ch_state = Some(ChState {
                        session_id: sid,
                        idle_secs,
                        tokens,
                        has_payload: true,
                    });
                    cx.notify();
                    return;
                }
            }
        }
        match self.chat_gate_verdict() {
            "ok" => {}
            verdict => {
                self.gate_dialog = Some(verdict);
                cx.notify();
                return;
            }
        }
        if !self.gate_submit_for_trust(cx) {
            return;
        }
        let snapshot = match self.native_composer_snapshot(cx) {
            Ok(snapshot) => Some(snapshot.to_json()),
            Err(error) => { self.status = error; cx.notify(); return; }
        };
        let original_text = text.clone();
        let text = expand_inline_pills(&text, &self.pending_inline_pills);
        let (goal_obj, goal_crit) = split_goal_criterion(&text);
        if self.selected.is_some() && self.goal_armed
            && self.gate_mode_start(ModeConfirm::Goal(goal_obj.clone(), goal_crit.clone()), cx) { return; }
        self.prediction = None;
        self.push_input_history(&text);
        if let Some(window) = clear_window {
            let input = self.input.clone();
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        } else {
            self.clear_input_pending = true;
            self.has_input_text = false;
        }
        match self.selected.clone() {
            Some(id) => {
                let attachments = std::mem::take(&mut self.pending_attachments);
                let skills = std::mem::take(&mut self.pending_skills);
                let pills_backup = std::mem::take(&mut self.pending_inline_pills);
                let attachments_backup = attachments.clone();
                let skills_backup = skills.clone();
                let text_backup = original_text.clone();
                let optimistic_ix = self.lines.len();
                self.occupied_backup = Some(OccupiedDraftBackup {
                    text: text_backup.clone(),
                    attachments: attachments_backup.clone(),
                    skills: skills_backup.clone(),
                    pills: pills_backup.clone(),
                    opt_line: Some((optimistic_ix, text.clone())),
                });
                self.lines.push(TurnLine {
                    kind: 0,
                    text: text.clone(),
                    err: false,
                    id: "local".into(),
                    created_at: String::new(),
                    item_status: String::new(),
                    tool_name: String::new(),
                    tool_summary: String::new(),
                    tool_chip: String::new(),
                    tool_status: String::new(),
                    tool_input_text: String::new(),
                tool_input_json: String::new(),
                    tool_output: String::new(),
                    reasoning_ms: None,
                    system_kind: String::new(),
                    system_text: String::new(),
                    origin_kind: String::new(),
                    media_ids: Vec::new(),
                    file_attachments: attachments_backup
                        .iter()
                        .map(|a| (a.name.clone(), a.media_type.clone()))
                        .collect(),
                    turn_number: 0,
                    is_compaction_error: false,
                    trigger: String::new(),
                    turn_id: String::new(),
                    origin_text: String::new(),
                    steer_phase: None,
                });
                self.at_bottom = true;
                self.pill_new = false;
                self.scroll.scroll_to_bottom();
                let was_running = self.is_running;
                self.is_running = true;
                if was_running
                    && self.running_send_steer
                    && intent == ComposerSendIntent::Current
                    && !self.running_tip_seen
                {
                    self.running_tip_seen = true;
                    self.running_tip_visible = true;
                    let mut merged_tip = read_local_json_for_init();
                    if let Some(obj) = merged_tip.as_object_mut() {
                        obj.insert(
                            "runningSteerTipSeen".to_string(),
                            Value::Bool(true),
                        );
                    }
                    self.settings_local("agent", "desktop-prefs.json", merged_tip, cx);
                }
                let want_steer = intent.wants_steer(was_running, self.running_send_steer);
                let steer_into_turn =
                    want_steer && (was_running || self.main_waitfor_waiting());
                let compact_barrier = self.pending_compact.is_some();
                if steer_into_turn && !compact_barrier {
                    if let Some(l) = self.lines.get_mut(optimistic_ix) {
                        l.steer_phase = Some("sending".to_string());
                    }
                }
                let goal_branch = self.goal_armed && !was_running;
                let send_result = if goal_branch {
                    self.goal_armed = false;
                    self.submit_native_prompt(UiCmd::GoalAndPrompt(
                        id,
                        goal_obj,
                        attachments,
                        skills,
                        self.swarm_on,
                        self.tower_on,
                        goal_crit,
                    ), snapshot.clone())
                } else if steer_into_turn {
                    let command = if compact_barrier {
                        UiCmd::SendPrompt(id, text, attachments, skills, self.swarm_on, self.tower_on)
                    } else {
                        UiCmd::SteerNow(id, text, attachments, skills, self.swarm_on, self.tower_on)
                    };
                    self.submit_native_prompt(command, snapshot.clone())
                } else if (was_running && !want_steer)
                    || self
                        .local_queue_by_session
                        .get(&id)
                        .is_some_and(|q| !q.is_empty())
                {
                    self.is_running = was_running;
                    self.enqueue_local_prompt(
                        &id,
                        text_backup.clone(),
                        attachments_backup.clone(),
                        skills_backup.clone(),
                        pills_backup.clone(),
                        self.swarm_on,
                        self.tower_on,
                        Some((optimistic_ix, text.clone())),
                    );
                    if let Some(entry) = self.local_queue_by_session.get_mut(&id).and_then(|queue| queue.last_mut()) { entry.snapshot = snapshot.clone(); }
                    self.occupied_backup = None;
                    self.resume_local_queue_if_idle(cx);
                    Ok(())
                } else {
                    self.submit_native_prompt(UiCmd::SendPrompt(
                        id,
                        text,
                        attachments,
                        skills,
                        self.swarm_on,
                        self.tower_on,
                    ), snapshot.clone())
                };
                if send_result.is_err() {
                    if optimistic_ix < self.lines.len() {
                        self.lines.remove(optimistic_ix);
                    }
                    self.is_running = was_running;
                    if goal_branch {
                        self.goal_armed = true;
                    }
                    self.pending_attachments = attachments_backup;
                    self.pending_skills = skills_backup;
                    self.pending_inline_pills = pills_backup;
                    self.input_refill_pending = Some(text_backup);
                    self.status = "发送失败：后端未连接，内容已恢复到输入框".into();
                }
            }
            None => {
                self.starting = true;
                let attachments = std::mem::take(&mut self.pending_attachments);
                let skills = std::mem::take(&mut self.pending_skills);
                let pills_backup = std::mem::take(&mut self.pending_inline_pills);
                let attachments_backup = attachments.clone();
                let skills_backup = skills.clone();
                let text_backup = original_text.clone();
                self.occupied_backup = Some(OccupiedDraftBackup {
                    text: text_backup.clone(),
                    attachments: attachments_backup.clone(),
                    skills: skills_backup.clone(),
                    pills: pills_backup.clone(),
                    opt_line: None,
                });
                if self.submit_native_prompt(UiCmd::NewSessionWithText(
                        text,
                        attachments,
                        skills,
                        self.swarm_on,
                        self.tower_on,
                        self.new_session_worktree_request(),
                    ), snapshot.clone()).is_err()
                {
                    self.starting = false;
                    self.pending_attachments = attachments_backup;
                    self.pending_skills = skills_backup;
                    self.pending_inline_pills = pills_backup;
                    self.input_refill_pending = Some(text_backup);
                    self.status = "发送失败：后端未连接，内容已恢复到输入框".into();
                }
            }
        }
        if let Some(sid) = self.selected.clone() {
            self.ch_activity_session = sid;
            self.ch_last_activity_ms = Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0),
            );
        }
        cx.notify();
    }
    pub fn composer_card(&self, th: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let has_input = self.has_input_text;
        let composer_blocked = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| s.wt_blocks_send())
            .unwrap_or(false);
        let can_send_now = !composer_blocked
            && (has_input
                || !self.pending_attachments.is_empty()
                || !self.pending_skills.is_empty()
                || !self.pending_inline_pills.is_empty()
                || self.starting);
        let send_bg = if can_send_now { th.send_bg } else { th.send_disabled };
        let send_fg = if can_send_now { th.send_icon } else { th.send_icon_disabled };
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let shadow_input = vec![BoxShadow {
            color: if focused {
                Rgba { r: 0.0, g: 89.0 / 255.0, b: 203.0 / 255.0, a: 0.14 }.into()
            } else {
                Rgba { r: 16.0 / 255.0, g: 41.0 / 255.0, b: 80.0 / 255.0, a: 0.06 }.into()
            },
            offset: if focused {
                point(px(0.0), px(0.0))
            } else {
                point(px(0.0), px(5.0))
            },
            blur_radius: if focused { px(0.0) } else { px(18.0) },
            spread_radius: if focused { px(3.0) } else { px(0.0) },
            inset: false,
        }];
        let selected_model = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| {
                if s.model.is_empty() {
                    "默认模型".to_string()
                } else {
                    s.model.clone()
                }
            })
            .unwrap_or_else(|| "默认模型".to_string());
        let pill_thinking_suffix: String = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .filter(|s| s.thinking_enabled)
            .map(|s| {
                if s.thinking_effort.is_empty() {
                    t(self.locale(), "composer.thinking_suffix").to_string()
                } else {
                    t(self.locale(), "composer.thinking_suffix_effort")
                        .replace("{level}", &s.thinking_effort)
                }
            })
            .unwrap_or_default();
        let pill_verdict = self.chat_gate_verdict();
        let (pill_label, pill_is_login_style): (String, bool) = match pill_verdict {
            "login" => (t(self.locale(), "login.action").to_string(), true),
            "pick-model" => (t(self.locale(), "login.pick_model").to_string(), false),
            "configure-model" => (
                t(self.locale(), "login.configure_models").to_string(),
                true,
            ),
            "upgrade"
                if self
                    .selected
                    .as_ref()
                    .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
                    .map(|s| s.model.is_empty())
                    .unwrap_or(true) =>
            {
                (t(self.locale(), "login.pick_model").to_string(), false)
            }
            _ => (
                format!("{selected_model}{pill_thinking_suffix}"),
                false,
            ),
        };
        let border_color = if focused { th.focus_line } else { th.composer_line };
        let (perm_label, perm_color, perm_glyph): (&'static str, Hsla, &'static str) =
            match self.perm_mode.as_str() {
                "yolo" => (t(self.locale(), "status.perm_yolo"), th.warning, "⛨"),
                "auto" => (t(self.locale(), "status.perm_auto"), th.danger, "⚡"),
                _ => (t(self.locale(), "status.perm_manual"), th.muted, "✋"),
            };
        let running = self.is_running;
        let btn_bg = send_bg;
        let btn_fg = send_fg;
        let btn_glyph = if self.starting { "◌" } else { "↑" };
        let ctx_label = if self.ctx_max > 0 {
            format!(
                "{} / {}",
                formatTokens::formatTokens(self.ctx_tokens as i64),
                formatTokens::formatTokens(self.ctx_max as i64)
            )
        } else {
            String::new()
        };
        let sel_id = self.selected.clone().unwrap_or_default();
        let undo_target = if self.is_running {
            None
        } else {
            self.undoable_openers().into_iter().next()
        };
        let undo_button_el: Option<AnyElement> = undo_target.clone().map(|(turn_id, opener_text, attachments)| {
            let session_id = sel_id.clone();
            div()
                .id("undo-btn")
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .hover(|d| d.bg(th.hover))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(th.muted)
                .child(t(self.locale(), "hdr.undo"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        if !session_id.is_empty() {
                            let _ = this.cmd_tx.send(UiCmd::UndoTurn(
                                session_id.clone(),
                                turn_id.clone(),
                                opener_text.clone(),
                                attachments.clone(),
                            ));
                        }
                        cx.notify();
                    }),
                )
                .into_any_element()
        });
        let mode_confirm_el: Option<AnyElement> = self.mode_confirm.as_ref().map(|kind| {
            let (label, stored_text) = match kind {
                ModeConfirm::Swarm(t) => ("启动 Swarm 任务", t.clone()),
                ModeConfirm::Goal(t, _) => ("创建目标", t.clone()),
                ModeConfirm::Hello(t) => ("启动 Hello World 任务", t.clone()),
            };
            let confirm_kind = kind.clone();
            let _ = label;
            let (sp_title_key, sp_notice_key) = match kind {
                ModeConfirm::Swarm(_) => ("sp.swarm_title", "sp.swarm_notice"),
                ModeConfirm::Hello(_) => ("sp.hello_title", "sp.hello_notice"),
                ModeConfirm::Goal(..) => {
                    if self.perm_mode == "yolo" {
                        ("sp.goal_title_yolo", "sp.goal_notice_yolo")
                    } else {
                        ("sp.goal_title_manual", "sp.goal_notice_manual")
                    }
                }
            };
            let sp_locale = self.locale();
            let mut text_col = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(t(sp_locale, sp_title_key)),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(t(sp_locale, sp_notice_key)),
                );
            if !stored_text.is_empty() {
                text_col = text_col.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(stored_text.clone()),
                );
            }
            let allow_manual = !(matches!(kind, ModeConfirm::Goal(..)) && self.perm_mode == "yolo");
            let mut options: Vec<(&'static str, String)> = vec![
                ("auto", t(sp_locale, "sp.auto_label").to_string()),
                ("yolo", t(sp_locale, "sp.yolo_label").to_string()),
            ];
            if allow_manual {
                options.push(("manual", t(sp_locale, "sp.manual_label").to_string()));
            }
            let mut bar = div()
                .mx(px(12.))
                .mt(px(8.))
                .flex()
                .items_center()
                .gap_2()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(12.))
                .border(px(1.))
                .border_color(th.accent)
                .bg(th.accent_soft)
                .child(text_col);
            for (ix, (choice, choice_label)) in options.into_iter().enumerate() {
                let choice_owned = choice.to_string();
                let kind_c = confirm_kind.clone();
                let is_current = self.perm_mode == choice;
                bar = bar.child(
                    div()
                        .id(("mode-confirm-choice", ix))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(if is_current { th.accent } else { th.line })
                        .when(is_current, |d| d.bg(th.accent_soft))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(choice_label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.mode_confirm = None;
                                this.set_permission(&choice_owned);
                                match &kind_c {
                                    ModeConfirm::Swarm(t) => {
                                        this.swarm_on = true;
                                        this.tower_on = false;
                                        this.spec_on = false;
                                        this.hello_on = false;
                                        this.persist_modes();
                                        if !t.is_empty() {
                                            this.send_task_text(t.clone(), cx);
                                        }
                                    }
                                    ModeConfirm::Goal(t, crit) => {
                                        let verdict = this.chat_gate_verdict();
                                        if verdict != "ok" {
                                            this.gate_dialog = Some(verdict);
                                            let mut refill = format!("/goal {t}");
                                            if let Some(c) = crit {
                                                if !c.is_empty() {
                                                    refill.push_str(&format!(" --done {c}"));
                                                }
                                            }
                                            this.input_refill_pending = Some(refill);
                                            this.goal_armed = false;
                                            cx.notify();
                                            return;
                                        }
                                        if !this.gate_submit_for_trust(cx) {
                                            let mut refill = format!("/goal {t}");
                                            if let Some(c) = crit {
                                                if !c.is_empty() {
                                                    refill.push_str(&format!(" --done {c}"));
                                                }
                                            }
                                            this.input_refill_pending = Some(refill);
                                            this.goal_armed = false;
                                            return;
                                        }
                                        if let Some(sid) = this.selected.clone() {
                                            let attachments = std::mem::take(&mut this.pending_attachments);
                                            let skills = std::mem::take(&mut this.pending_skills);
                                            this.goal_armed = false;
                                            this.is_running = true;
                                            let _ = this.cmd_tx.send(UiCmd::GoalAndPrompt(
                                                sid,
                                                t.clone(),
                                                attachments,
                                                skills,
                                                this.swarm_on,
                                                this.tower_on,
                                                crit.clone(),
                                            ));
                                        }
                                    }
                                    ModeConfirm::Hello(t) => {
                                        this.hello_on = true;
                                        this.tower_on = false;
                                        this.swarm_on = false;
                                        this.spec_on = false;
                                        if let Some(sid) = this.selected.clone() {
                                            let cfg = if t.is_empty() {
                                                json!({ "hello_world_mode": true })
                                            } else {
                                                json!({ "hello_world_mode": { "enabled": true, "trigger": "task", "task": t } })
                                            };
                                            let _ = this.cmd_tx.send(UiCmd::SetAgentConfig(sid, cfg));
                                        }
                                        if !t.is_empty() {
                                            this.send_task_text(t.clone(), cx);
                                        }
                                    }
                                }
                                cx.notify();
                            }),
                        ),
                );
            }
            bar = bar.child(
                    div()
                        .id("mode-confirm-cancel")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child("取消")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                let kind = this.mode_confirm.take();
                                if let Some(k) = kind {
                                    let refill = match &k {
                                        ModeConfirm::Swarm(t) => {
                                            if t.is_empty() {
                                                "/swarm".to_string()
                                            } else {
                                                format!("/swarm {t}")
                                            }
                                        }
                                        ModeConfirm::Hello(t) => {
                                            if t.is_empty() {
                                                "/hello-world".to_string()
                                            } else {
                                                format!("/hello-world {t}")
                                            }
                                        }
                                        ModeConfirm::Goal(t, crit) => {
                                            let mut s = format!("/goal {t}");
                                            if let Some(c) = crit {
                                                if !c.is_empty() {
                                                    s.push_str(&format!(" --done {c}"));
                                                }
                                            }
                                            s
                                        }
                                    };
                                    this.input_refill_pending = Some(refill);
                                }
                                this.goal_armed = false;
                                cx.notify();
                            }),
                        ),
                );
            bar.into_any_element()
        });
        let quit_el: Option<AnyElement> = if self.quit_confirm_pending {
            let message = match (self.is_running, self.last_remote_enabled) {
                (true, true) => "有任务正在运行且远程控制已开启，退出将中断这些任务并断开远程连接。",
                (true, false) => "有任务正在运行，退出将中断这些任务。",
                (false, true) => "远程控制已开启，退出将断开远程连接。",
                (false, false) => "确定要退出吗？",
            };
            let dont_ask = self.quit_dont_ask;
            Some(
                div()
                    .mx(px(16.))
                    .mt(px(8.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.danger_bd)
                    .bg(th.danger_soft)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(format!("退出应用？{message}")),
                    )
                    .child(
                        div()
                            .id("quit-dontask")
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(if dont_ask { "☑ 不再询问" } else { "☐ 不再询问" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.quit_dont_ask = !this.quit_dont_ask;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("quit-confirm")
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child("退出")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.quit_confirm_pending = false;
                                    if this.quit_dont_ask {
                                        this.tm_write_pref(
                                            "quitDontAsk",
                                            Value::Bool(true),
                                        );
                                    }
                                    this.capture_panel_snapshot();
                                    mark_clean_exit();
                                    cx.quit();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("quit-cancel")
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child("取消")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.quit_confirm_pending = false;
                                    cx.notify();
                                }),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let gate_el: Option<AnyElement> = self.gate_dialog.map(|verdict| {
            let (title, message, action_label) = match verdict {
                "login" => ("需要登录", "登录后才能发送消息。", "去登录"),
                "upgrade" => (
                    "需要升级套餐",
                    "当前为免费套餐，托管模型需要升级后才能发送。",
                    "立即升级",
                ),
                "pick-model" => ("请选择模型", "请选择一个可用模型后发送。", "选择模型"),
                _ => (
                    "需要配置模型",
                    "请先配置可用模型后发送。",
                    "配置模型",
                ),
            };
            div()
                .mx(px(16.))
                .mt(px(8.))
                .flex()
                .items_center()
                .gap_2()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(12.))
                .border(px(1.))
                .border_color(th.accent)
                .bg(th.accent_soft)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(format!("{title}：{message}")),
                )
                .child(div().id("gate-confirm").px(px(10.)).py(px(4.)).rounded(px(6.)).cursor_pointer().text_size(px(12.)).text_color(th.text).child(action_label).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, window, cx| {
                        this.gate_dialog = None;
                        match verdict {
                            "login" | "upgrade" => this.open_settings_section("account", cx),
                            "pick-model" => {
                                this.open_composer_model_menu(window, cx);
                            }
                            _ => this.open_settings_section("providers", cx),
                        }
                        cx.notify();
                    }),
                ))
                .child(div().id("gate-cancel").px(px(10.)).py(px(4.)).rounded(px(6.)).cursor_pointer().text_size(px(12.)).text_color(th.muted).child("取消").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.gate_dialog = None;
                        cx.notify();
                    }),
                ))
                .into_any_element()
        });
        let trust_el: Option<AnyElement> = if self.show_trust_dialog() {
            let trust_locale = self.locale();
            let trust_root = self.active_trust_root().unwrap_or_default();
            let trust_key = self.active_trust_key().unwrap_or_default();
            let trust_error = self.workspace_trust.errors.get(&trust_key).cloned();
            let trust_busy = self.workspace_trust.pending.contains_key(&trust_key);
            let confirm_key = trust_key.clone();
            let confirm_btn = div()
                .id("workspace-trust-confirm")
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(th.text)
                .child(t(trust_locale, "workspace.trust.trustAction"))
                .when(trust_busy, |button| button.opacity(0.5))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        if !trust_busy && this.active_trust_key().as_deref() == Some(confirm_key.as_str()) {
                            this.trust_active_workspace(cx);
                        }
                    }),
                )
                .into_any_element();
            let reject_key = trust_key.clone();
            let reject_btn = div()
                .id("workspace-trust-reject")
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(t(trust_locale, "workspace.trust.rejectAction"))
                .when(trust_busy, |button| button.opacity(0.5))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        if !trust_busy && this.active_trust_key().as_deref() == Some(reject_key.as_str()) {
                            this.reject_active_trust(cx);
                        }
                    }),
                )
                .into_any_element();
            let mut actions = vec![confirm_btn, reject_btn];
            if trust_error.is_some() && !trust_busy {
                actions.push(div().id("workspace-trust-retry").px(px(10.)).py(px(4.)).rounded(px(6.)).cursor_pointer()
                    .text_size(px(12.)).text_color(th.accent).child(t(trust_locale, "common.errorBoundaryRetry"))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        if this.active_trust_key().as_deref() == Some(trust_key.as_str()) { this.fetch_active_trust(cx); }
                    })).into_any_element());
            }
            Some(
                crate::packages::app_components::src::chat::workspace_trust_dialog::workspace_trust_dialog_el(
                    &trust_root,
                    t(trust_locale, "workspace.trust.title"),
                    trust_error.as_deref(),
                    trust_busy.then(|| t(trust_locale, "workspace.trust.checking")),
                    actions,
                    th,
                )
                .mx(px(16.))
                .mt(px(8.))
                .border_color(th.accent)
                .bg(th.accent_soft)
                .into_any_element(),
            )
        } else {
            None
        };
        let delete_confirm_el: Option<AnyElement> = self.pending_delete_id.as_ref().map(|did| {
            let row = self.sessions.iter().find(|s| &s.id == did);
            let title = row.map(|s| s.title.clone()).unwrap_or_default();
            let wt_path = row
                .and_then(|s| s.worktree.as_ref())
                .and_then(|w| w.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let has_wt = !wt_path.is_empty();
            let del_id = did.clone();
            let main_text = if has_wt {
                t(self.locale(), "wt.del_session_target").replace("{title}", &title)
            } else {
                tr_fmt_named(self.locale(), "确认删除会话「{title}」？此操作不可撤销。", &[("title", (title).to_string())])
            };
            let mut col = div().flex().flex_col().gap(px(6.));
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.danger)
                            .child(main_text),
                    )
                    .child(
                        div()
                            .id("delete-confirm-btn")
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            .bg(th.danger)
                            .child("删除")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let id = del_id.clone();
                                    this.pending_delete_id = None;
                                    this.delete_session(id, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("delete-cancel-btn")
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child("取消")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.pending_delete_id = None;
                                    cx.notify();
                                }),
                            ),
                    ),
            );
            if has_wt {
                let inspect_item = self
                    .wt_inspect
                    .as_ref()
                    .and_then(|d| d.get("items"))
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter()
                            .find(|it| it.get("path").and_then(Value::as_str) == Some(wt_path.as_str()))
                    });
                let inspect_failed = self.wt_inspect.as_ref().is_some_and(|d| {
                    d.get("error").is_some()
                        || d.get("errors")
                            .and_then(|e| e.get(&wt_path))
                            .is_some()
                });
                let risk_text: String = if let Some(item) = inspect_item {
                    let files = item
                        .get("uncommitted_files")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let commits = if self.wt_delete_branch {
                        item.get("unpushed_commits").and_then(Value::as_i64).unwrap_or(0)
                    } else {
                        0
                    };
                    let files_s = t(self.locale(), "wt.del_files")
                        .replace("{n}", &files.to_string());
                    let commits_s = t(self.locale(), "wt.del_commits")
                        .replace("{n}", &commits.to_string());
                    if files > 0 && commits > 0 {
                        t(self.locale(), "wt.del_risk_both")
                            .replace("{files}", &files_s)
                            .replace("{commits}", &commits_s)
                    } else if files > 0 {
                        t(self.locale(), "wt.del_risk_one").replace("{what}", &files_s)
                    } else if commits > 0 {
                        t(self.locale(), "wt.del_risk_one").replace("{what}", &commits_s)
                    } else if self.wt_delete_branch {
                        t(self.locale(), "wt.del_no_risk_branch").to_string()
                    } else {
                        t(self.locale(), "wt.del_no_risk").to_string()
                    }
                } else if inspect_failed {
                    t(self.locale(), "wt.del_risk_unknown").to_string()
                } else {
                    String::new()
                };
                if !risk_text.is_empty() {
                    let risky = risk_text != t(self.locale(), "wt.del_no_risk")
                        && risk_text != t(self.locale(), "wt.del_no_risk_branch");
                    col = col.child(
                        div()
                            .text_size(px(12.))
                            .text_color(if risky { th.danger } else { th.muted })
                            .child(risk_text),
                    );
                }
                if let Some(item) = inspect_item {
                    let others = item
                        .get("sessions")
                        .and_then(Value::as_array)
                        .map(|a| a.len().saturating_sub(1))
                        .unwrap_or(0);
                    if others > 0 {
                        col = col.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(
                                    t(self.locale(), "wt.del_sessions")
                                        .replace("{n}", &others.to_string()),
                                ),
                        );
                    }
                }
                let on = self.wt_delete_branch;
                col = col.child(
                    div()
                        .id("wt-delete-branch-toggle")
                        .flex_none()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .when(on, |d| d.bg(th.selected))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(t(self.locale(), "wt.del_also_branch")),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.wt_delete_branch = !this.wt_delete_branch;
                                cx.notify();
                            }),
                        ),
                );
            }
            div()
                .mx(px(16.))
                .mt(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(12.))
                .border(px(1.))
                .border_color(th.danger_bd)
                .bg(th.danger_soft)
                .child(col)
                .into_any_element()
        });
        let fu_el: Option<AnyElement> = self.fu_dialog_el(th, cx);
        let update_el: Option<AnyElement> = self.update_dialog_el(th, window, cx);
        let undo_selector_el: Option<AnyElement> = self.undo_selector_el(th, cx);
        let fb_popover_el: Option<AnyElement> = self.fb_popover_el(th, cx);
        let login_el: Option<AnyElement> = self.login_el(th, cx);
        let mr_el: Option<AnyElement> = self.membership_revoked_el(th, cx);
        let model_switch_el: Option<AnyElement> = self.ms_dialog_el(th, cx);
        let cache_hint_el: Option<AnyElement> = self.ch_dialog_el(th, cx);
        let optimize_dialog_el: Option<AnyElement> = self.optimize_dialog_el(th, cx);
        let rating_el: Option<AnyElement> = match &self.rating {
            Some(RatingPhase::Open { appearance_id, survey }) => {
                let question = if survey == "long_context" {
                    "这次长上下文中，Kimi 表现如何？"
                } else {
                    "这次会话中，Kimi 表现如何？"
                };
                let mut row = div()
                    .mx(px(16.))
                    .mt(px(8.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(self.tr_text(question)),
                    );
                for (rix, resp) in crate::packages::app_components::src::chat::SessionRatingRow::RESPONSES.iter().enumerate() {
                    let resp = *resp;
                    let label = crate::packages::app_components::src::chat::SessionRatingRow::label_for(resp, self.locale());
                    let resp_owned = resp.to_string();
                    let app_owned = appearance_id.clone();
                    let survey_owned = survey.clone();
                    let rate_sid = sel_id.clone();
                    row = row.child(
                        div()
                            .id(("rating-btn", rix))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded_full()
                            .border(px(1.))
                            .border_color(th.line)
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(label)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    if rate_sid.is_empty() {
                                        return;
                                    }
                                    this.rating_gen += 1;
                                    let gen = this.rating_gen;
                                    this.rating = Some(RatingPhase::Pending {
                                        appearance_id: app_owned.clone(),
                                        response: resp_owned.clone(),
                                        gen,
                                        survey: survey_owned.clone(),
                                    });
                                    let _ = this.cmd_tx.send(UiCmd::RateDelayRespond(
                                        rate_sid.clone(),
                                        app_owned.clone(),
                                        resp_owned.clone(),
                                        gen,
                                    ));
                                    cx.notify();
                                }),
                            ),
                    );
                }
                Some(row.into_any_element())
            }
            Some(RatingPhase::Pending { appearance_id, response, gen, survey }) => {
                let _label = match response.as_str() {
                    "bad" => "差",
                    "fine" => "一般",
                    _ => "好",
                };
                let app_owned = appearance_id.clone();
                let survey_owned = survey.clone();
                let pending_gen = *gen;
                Some(
                    div()
                        .mx(px(16.))
                        .mt(px(8.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(self.tr_text("感谢你的反馈")),
                        )
                        .child(
                            div()
                                .id("rating-undo")
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child("撤销")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if let Some(RatingPhase::Pending {
                                            appearance_id: cur,
                                            gen: cur_gen,
                                            ..
                                        }) = &this.rating
                                        {
                                            if *cur_gen == pending_gen {
                                                this.rating = Some(RatingPhase::Open {
                                                    appearance_id: cur.clone(),
                                                    survey: survey_owned.clone(),
                                                });
                                                let _ = app_owned.clone();
                                            }
                                        }
                                        this.rating_gen += 1;
                                        cx.notify();
                                    }),
                                ),
                        )
                        .into_any_element(),
                )
            }
            Some(RatingPhase::Thanks { .. }) => Some(
                div()
                    .mx(px(16.))
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(self.tr_text("感谢你的反馈"))
                    .into_any_element(),
            ),
            None => None,
        };
        let skills_chips_el: Option<AnyElement> = if !self.pending_skills.is_empty() {
            let mut row = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .mx(px(16.))
                .mt(px(8.));
            for (six, (sname, _spath, sargs)) in self.pending_skills.iter().enumerate() {
                let label = if sargs.trim().is_empty() {
                    format!("/{}", truncate_mention_name(sname))
                } else {
                    format!(
                        "/{} {}",
                        truncate_mention_name(sname),
                        truncate_chars_ellipsis(sargs.trim(), 24)
                    )
                };
                row = row.child(
                    div()
                        .id(("skill-chip", six))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(7.))
                        .bg(th.sunken)
                        .border(px(1.))
                        .border_color(th.line)
                        .child(div().text_size(px(12.)).text_color(th.text).child(label))
                        .child(
                            div()
                                .id(("skill-chip-x", six))
                                .px(px(4.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child("×")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if six < this.pending_skills.len() {
                                            this.pending_skills.remove(six);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        ),
                );
            }
            Some(row.into_any_element())
        } else {
            None
        };
        let optimize_el: Option<AnyElement> = if has_input && !sel_id.is_empty() {
            let opt_sid = sel_id.clone();
            Some(
                div()
                    .id("optimize-btn")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(t(self.locale(), "hdr.optimize"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let text = this.input.read(cx).value().trim().to_string();
                            if text.is_empty() {
                                return;
                            }
                            this.optimize_draft(opt_sid.clone(), text, cx);
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let prediction_el: Option<AnyElement> = if !has_input {
            self.prediction.as_ref().map(|text| {
                let fill = text.clone();
                div()
                    .id("prediction-chip")
                    .mx(px(16.))
                    .mt(px(8.))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .bg(th.sunken)
                    .border(px(1.))
                    .border_color(th.line)
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(format!("💡 {fill}"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.input_refill_pending = Some(fill.clone());
                            this.prediction = None;
                            cx.notify();
                        }),
                    )
                    .into_any_element()
            })
        } else {
            None
        };
        let lock_el: Option<AnyElement> = if self.lock_blocked && self.occupied_pending.is_none() && !sel_id.is_empty() {
            let lock_sid = sel_id.clone();
            Some(
                div()
                    .id("takeover-btn")
                    .mx(px(16.))
                    .mt(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(12.))
                    .bg(th.danger_soft)
                    .border(px(1.))
                    .border_color(th.danger_bd)
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child("会话被其他进程锁定，点击接管")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = this.cmd_tx.send(UiCmd::TakeoverSession(lock_sid.clone()));
                            this.lock_blocked = false;
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let occupied_el: Option<AnyElement> = match self.occupied_pending.clone() {
            Some(p) if !sel_id.is_empty() && p.session_id == sel_id => {
                let occ_locale = self.locale();
                let stage2 = p.stage >= 2;
                let (title, message, confirm_label) = if stage2 {
                    (
                        t(occ_locale, "warnings.sessionOccupied.stillTitle").to_string(),
                        t(occ_locale, "warnings.sessionOccupied.takeoverMessage").to_string(),
                        t(occ_locale, "warnings.sessionOccupied.takeover").to_string(),
                    )
                } else {
                    (
                        t(occ_locale, "warnings.sessionOccupied.title").to_string(),
                        if p.holder_display.is_empty() {
                            t(occ_locale, "warnings.sessionOccupied.message").to_string()
                        } else {
                            t(occ_locale, "warnings.sessionOccupied.messageWithClient")
                                .replace("{client}", &p.holder_display)
                        },
                        t(occ_locale, "warnings.sessionOccupied.retry").to_string(),
                    )
                };
                let confirm_color = if stage2 { th.danger } else { th.accent };
                Some(
                    div()
                        .mx(px(16.))
                        .mt(px(8.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(12.))
                        .border(px(1.))
                        .border_color(if stage2 { th.danger_bd } else { th.accent })
                        .bg(if stage2 { th.danger_soft } else { th.accent_soft })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.text)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(th.muted)
                                        .child(message),
                                ),
                        )
                        .child(
                            div()
                                .id("occupied-confirm")
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(confirm_color)
                                .child(confirm_label)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        let pending = this.occupied_pending.take();
                                        match pending {
                                            Some(p)
                                                if this.selected.as_deref()
                                                    == Some(p.session_id.as_str()) =>
                                            {
                                                this.occupied_backup = None;
                                                let takeover = p.stage >= 2;
                                                let _ = this.cmd_tx.send(
                                                    UiCmd::OccupiedConfirm(p.retry, takeover),
                                                );
                                                this.is_running = true;
                                            }
                                            Some(p) => {
                                                this.dismiss_occupied(p);
                                            }
                                            None => {}
                                        }
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            div()
                                .id("occupied-cancel")
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(occ_locale, "common.cancel"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        let pending = this.occupied_pending.take();
                                        if let Some(p) = pending {
                                            this.dismiss_occupied(p);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        )
                        .into_any_element(),
                )
            }
            _ => None,
        };
        let thinking_chip_el: Option<AnyElement> = if !sel_id.is_empty() {
            let row = self.selected.as_ref().and_then(|id| self.sessions.iter().find(|s| &s.id == id));
            let (level_label, levels): (String, Vec<String>) = match row {
                Some(r) => {
                    let efforts = self
                        .models
                        .iter()
                        .find(|m| m.id == r.model)
                        .map(|m| m.efforts.clone())
                        .unwrap_or_default();
                    let current = if !r.thinking_enabled {
                        "off".to_string()
                    } else if !r.thinking_effort.is_empty() {
                        r.thinking_effort.clone()
                    } else if efforts.is_empty() {
                        "on".to_string()
                    } else {
                        String::new()
                    };
                    let mut lv: Vec<String> = vec!["off".to_string()];
                    if efforts.is_empty() {
                        lv.push("on".to_string());
                    } else {
                        lv.extend(efforts.iter().cloned());
                    }
                    let label = if current.is_empty() {
                        "默认".to_string()
                    } else {
                        current.clone()
                    };
                    (label, lv)
                }
                None => (String::new(), Vec::new()),
            };
            if level_label.is_empty() {
                None
            } else {
                let think_sid = sel_id.clone();
                let current_level = if !row.map(|r| r.thinking_enabled).unwrap_or(true) {
                    "off".to_string()
                } else {
                    row.map(|r| r.thinking_effort.clone()).unwrap_or_default()
                };
                let effort_desc: Option<String> = {
                    let provider = row
                        .and_then(|r| self.models.iter().find(|m| m.id == r.model))
                        .map(|m| m.provider.clone())
                        .unwrap_or_default();
                    if provider == crate::packages::app_core::src::lib::provider_form::MANAGED_KIMI_CODE_PROVIDER_ID {
                        self.cc_effort_descs
                            .as_ref()
                            .filter(|d| d.get("enable").and_then(Value::as_bool) == Some(true))
                            .and_then(|d| d.get("items")?.get(current_level.as_str()))
                            .and_then(|item| resolve_localized(item, self.locale()))
                    } else {
                        None
                    }
                };
                let mut chip = div()
                    .id("thinking-chip")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(tr_fmt_named(self.locale(), "思考·{level_label}", &[("level_label", (level_label).to_string())]));
                if let Some(desc) = effort_desc {
                    chip = chip.child(
                        div()
                            .ml(px(6.))
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(desc),
                    );
                }
                Some(
                    chip
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if levels.len() > 1 {
                                    let idx = levels
                                        .iter()
                                        .position(|l| *l == current_level)
                                        .unwrap_or(usize::MAX);
                                    let next = if idx == usize::MAX {
                                        levels[0].clone()
                                    } else {
                                        levels[(idx + 1) % levels.len()].clone()
                                    };
                                    let _ = this.cmd_tx.send(UiCmd::SetThinking(
                                        think_sid.clone(),
                                        next,
                                    ));
                                }
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                )
            }
        } else {
            None
        };
        let swarm_chip_el: Option<AnyElement> = if self.swarm_on && !sel_id.is_empty() {
            let swarm_sid = sel_id.clone();
            let on = self.swarm_on;
            Some(
                div()
                    .id("swarm-chip")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .when(on, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!on, |d| d.text_color(th.muted))
                    .child(t(self.locale(), "status.swarm_label"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.swarm_on = !this.swarm_on;
                            if this.swarm_on {
                                this.tower_on = false;
                                this.spec_on = false;
                                this.hello_on = false;
                                let loc = this.locale();
                                let tr_fn = move |key: &str, _params: Option<&serde_json::Map<String, Value>>| {
                                    t(loc, key).to_string()
                                };
                                let warn = crate::packages::app_client::src::lib::mode_notifications::notify_swarm_mode_enabled(&tr_fn);
                                if !warn.title.is_empty() {
                                    this.status = warn.title;
                                }
                            }
                            if !swarm_sid.is_empty() {
                                let _ = this.cmd_tx.send(UiCmd::SetModes(
                                    swarm_sid.clone(),
                                    Some(this.swarm_on),
                                    Some(this.tower_on),
                                ));
                            }
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let tower_chip_el: Option<AnyElement> = if self.tower_on && !sel_id.is_empty() {
            let tower_sid = sel_id.clone();
            let on = self.tower_on;
            Some(
                div()
                    .id("tower-chip")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .when(on, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!on, |d| d.text_color(th.muted))
                    .child(t(self.locale(), "status.tower_label"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.tower_on = !this.tower_on;
                            if this.tower_on {
                                this.swarm_on = false;
                                this.spec_on = false;
                                this.hello_on = false;
                                if let Some(row) =
                                    this.sessions.iter_mut().find(|s| s.id == tower_sid)
                                {
                                    row.plan_mode = false;
                                }
                            }
                            if !tower_sid.is_empty() {
                                let _ = this.cmd_tx.send(UiCmd::SetModes(
                                    tower_sid.clone(),
                                    Some(this.swarm_on),
                                    Some(this.tower_on),
                                ));
                            }
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let plan_chip_el: Option<AnyElement> = if !sel_id.is_empty() {
            let on = self.current_plan_mode();
            let plan_sid = sel_id.clone();
            Some(
                div()
                    .id("plan-chip")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .when(on, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!on, |d| d.text_color(th.muted))
                    .child(t(self.locale(), "hdr.plan"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if !on {
                                this.tower_on = false;
                                this.persist_modes();
                            }
                            let _ = this.cmd_tx.send(UiCmd::SetPlanMode(plan_sid.clone(), !on));
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let steer_button_el: Option<AnyElement> = if running && has_input {
            let steer_session = sel_id.clone();
            Some(
                div()
                    .id("steer-btn")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(t(self.locale(), "hdr.steer"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            let text = this.input.read(cx).value().to_string();
                            let text = text.trim().to_string();
                            if text.is_empty() || steer_session.is_empty() {
                                return;
                            }
                            if !this.gate_submit_for_trust(cx) {
                                return;
                            }
                            let text = expand_inline_pills(&text, &this.pending_inline_pills);
                            this.pending_inline_pills.clear();
                            let attachments = std::mem::take(&mut this.pending_attachments);
                            let skills = std::mem::take(&mut this.pending_skills);
                            let input = this.input.clone();
                            input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                            });
                            this.has_input_text = false;
                            let queued_ids: Vec<String> = this
                                .queued_prompts
                                .iter()
                                .map(|q| q.id.clone())
                                .filter(|q| !q.is_empty())
                                .collect();
                            if !queued_ids.is_empty() {
                                let _ = this.cmd_tx.send(UiCmd::SteerQueued(
                                    steer_session.clone(),
                                    queued_ids,
                                ));
                            }
                            if this.pending_compact.is_some() {
                                let _ = this.cmd_tx.send(UiCmd::SendPrompt(
                                    steer_session.clone(),
                                    text,
                                    attachments,
                                    skills,
                                    this.swarm_on,
                                    this.tower_on,
                                ));
                            } else {
                                let _ = this.cmd_tx.send(UiCmd::SteerNow(
                                    steer_session.clone(),
                                    text,
                                    attachments,
                                    skills,
                                    this.swarm_on,
                                    this.tower_on,
                                ));
                            }
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let interrupt_armed = self
            .esc_armed_until
            .map(|d| std::time::Instant::now() < d)
            .unwrap_or(false);
        let stop_button_el: Option<AnyElement> = if running {
            let stop_session = sel_id.clone();
            Some(
                div()
                    .id("stop-btn")
                    .w(px(32.))
                    .h(px(32.))
                    .flex_none()
                    .rounded_full()
                    .bg(th.subtle)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .hover(|d| d.bg(th.danger).text_color(hsla(0.0, 0.0, 1.0, 1.0)))
                    .cursor_pointer()
                    .when(interrupt_armed, |d| d.child("ESC"))
                    .when(!interrupt_armed, |d| d.child(svg().path("kimi/stop.svg").size(px(12.)).text_color(th.danger)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if let Some(id) = this.selected.clone().filter(|s| !s.is_empty()).or(if stop_session.is_empty() { None } else { Some(stop_session.clone()) }) {
                                if let Some(pid) = this.last_prompt_id.clone() {
                                    let _ = this.cmd_tx.send(UiCmd::AbortPrompt(id, pid));
                                } else {
                                    let _ = this.cmd_tx.send(UiCmd::CancelSession(id));
                                }
                                this.status = "正在停止…".into();
                            }
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let mut attachment_chips: Option<AnyElement> = None;
        if !self.pending_attachments.is_empty() {
            let media_entries: Vec<crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry> =
                self.pending_attachments
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| a.media_type.starts_with("image/") || a.media_type.starts_with("video/"))
                    .map(|(idx, a)| {
                        let kind = if a.media_type.starts_with("video/") {
                            crate::packages::app_composer::src::features::attachment::entry::AttachmentKind::Video
                        } else {
                            crate::packages::app_composer::src::features::attachment::entry::AttachmentKind::Image
                        };
                        crate::packages::app_composer::src::features::attachment::entry::AttachmentEntry {
                            att_id: format!("att-{idx}"),
                            key: format!("att-{idx}"),
                            kind,
                            name: a.name.clone(),
                            media_ordinal: None,
                            size: Some(a.size as f64),
                            media_type: Some(a.media_type.clone()),
                            last_modified: None,
                            path: None,
                            ref_count: 1.0,
                            uploading: false,
                            upload_progress: None,
                            file_id: (!a.id.is_empty()).then(|| a.id.clone()),
                            session_id: self.selected.clone(),
                            error: None,
                            preview_url: None,
                            thumbnail_url: None,
                            purpose: None,
                            browser_asset_id: None,
                            remote_source: None,
                        }
                    })
                    .collect();
            let mut chip_row = div()
                .flex()
                .flex_col()
                .gap_1()
                .px(px(16.))
                .pt(px(10.));
            if !media_entries.is_empty() {
                chip_row = chip_row.child(
                    crate::packages::app_components::src::composer::ComposerMediaRail::composer_media_rail_el(
                        &media_entries,
                        th,
                    ),
                );
            }
            let mut badges_row = div().flex().flex_wrap().gap_2();
            for (aix, att) in self.pending_attachments.iter().enumerate() {
                let label = truncate_mention_name(&att.name);
                let att_glyph = if att.media_type.starts_with("image/") {
                    "▣"
                } else if att.media_type.starts_with("video/") {
                    "▶"
                } else {
                    "▤"
                };
                badges_row = badges_row.child(
                    div()
                        .id(("attach-chip", aix))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(7.))
                        .bg(th.sunken)
                        .border(px(1.))
                        .border_color(th.line)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(att_glyph),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(label),
                        )
                        .child(
                            div()
                                .id(("attach-chip-x", aix))
                                .px(px(4.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child("×")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if aix < this.pending_attachments.len() {
                                            this.pending_attachments.remove(aix);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        ),
                );
            }
            chip_row = chip_row.child(badges_row);
            attachment_chips = Some(chip_row.into_any_element());
        }
        let mut inline_pill_chips: Option<AnyElement> = None;
        if !self.pending_inline_pills.is_empty() {
            let pasted_preview = self.pending_inline_pills.iter().find_map(|p| match &p.kind {
                InlinePillKind::Pasted(text) => Some(text.clone()),
                _ => None,
            });
            let mut pill_row = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .mx(px(16.))
                .mt(px(8.));
            if let Some(pasted_text) = pasted_preview {
                pill_row = pill_row.child(
                    crate::packages::app_components::src::dialogs::PastedTextDialog::pasted_text_dialog_el(
                        &pasted_text_pill_label(&pasted_text),
                        &pasted_text,
                        false,
                        false,
                        false,
                        self.locale(),
                        th,
                        Vec::new(),
                    ),
                );
            }
            for (pix, pill) in self.pending_inline_pills.iter().enumerate() {
                let (pill_glyph, pill_label, pill_detail, pill_click_ref) = match &pill.kind {
                    InlinePillKind::Pasted(text) => (
                        "≣",
                        pasted_text_pill_label(text),
                        format!(
                            " · {}",
                            t(self.locale(), "composer.pastedTextLines").replace(
                                "{n}",
                                &pasted_text_line_count(text).to_string()
                            )
                        ),
                        None,
                    ),
                    InlinePillKind::Quote { text, comment, .. } => (
                        "❝",
                        quote_pill_label(text),
                        if comment.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", quote_pill_label(comment))
                        },
                        None,
                    ),
                    InlinePillKind::BrowserReference { ref_id, label } => {
                        let comment = self
                            .browser_references
                            .iter()
                            .find(|r| &r.id == ref_id)
                            .and_then(|r| r.comment.clone())
                            .unwrap_or_default();
                        (
                            "◎",
                            truncate_chars_ellipsis(label, 32),
                            if comment.is_empty() {
                                String::new()
                            } else {
                                format!(
                                    " · {}",
                                    truncate_chars_ellipsis(&comment, 32)
                                )
                            },
                            Some(ref_id.clone()),
                        )
                    }
                };
                pill_row = pill_row.child(
                    div()
                        .id(("inline-pill-chip", pix))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(7.))
                        .bg(th.sunken)
                        .border(px(1.))
                        .border_color(th.line)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(pill_glyph),
                        )
                        .child(pill_click_ref.as_deref().and_then(|reference_id| self.browser_reference_editor(reference_id, &pill_label, cx))
                            .unwrap_or_else(|| div().text_size(px(12.)).text_color(th.text).child(pill_label).into_any_element()))
                        .when(!pill_detail.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(pill_detail),
                            )
                        })
                        .child(
                            div()
                                .id(("inline-pill-chip-x", pix))
                                .px(px(4.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child("×")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        if pix < this.pending_inline_pills.len() {
                                            this.pending_inline_pills.remove(pix);
                                            this.browser_annotation_sync_markers(cx);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        ),
                );
            }
            inline_pill_chips = Some(pill_row.into_any_element());
        }
        let menu_shadow = vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.08),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(-6.0),
            inset: false,
        }];
        let mention_menu: Option<AnyElement> = self.composer_mention_menu_el(th, cx);
        let slash_menu: Option<AnyElement> = self.composer_slash_menu_el(th, cx);
        let mut attach_menu: Option<AnyElement> = None;
        if self.show_attach_menu {
            let mut items: Vec<AnyElement> = Vec::new();
            for (ix, (id, label_key, desc_key)) in [
                ("file", "attach.file", "attach.file.desc"),
                ("screenshot", "attach.screenshot", "attach.screenshot.desc"),
                ("goal", "attach.goal", "attach.goal.desc"),
                ("plan", "attach.plan", "attach.plan.desc"),
                ("swarm", "attach.swarm", "attach.swarm.desc"),
                ("tower", "attach.tower", "attach.tower.desc"),
            ]
            .iter()
            .enumerate()
            {
                let id = *id;
                let label = t(self.locale(), label_key);
                let desc = t(self.locale(), desc_key);
                items.push(
                    div()
                        .id(("attach-menu-item", ix))
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(desc),
                        )
                        .when(id == "screenshot", |d| {
                            d.child(
                                crate::packages::app_components::src::composer::ComposerScreenshotShortcut::composer_screenshot_shortcut_el(
                                    &["Ctrl".into(), "Shift".into(), "S".into()],
                                    false,
                                    None,
                                    th,
                                ),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.show_attach_menu = false;
                                match id {
                                    "file" => {
                                        let origin = this.upload_origin();
                                        let _ = this.cmd_tx.send(UiCmd::PickFiles(origin));
                                    }
                                    "goal" => {
                                        if this.goal_text.is_some() {
                                            this.dock_panel =
                                                Some("goal".to_string());
                                        } else if !this.goal_armed {
                                            if this.current_plan_mode() {
                                                if let Some(pid) = this.selected.clone() {
                                                    let _ = this.cmd_tx.send(
                                                        UiCmd::SetPlanMode(pid, false),
                                                    );
                                                }
                                            }
                                            this.goal_armed = true;
                                        }
                                    }
                                    "plan" => {
                                        if let Some(id) = this.selected.clone() {
                                            if !this.current_plan_mode() {
                                                if this.goal_armed {
                                                    this.goal_armed = false;
                                                }
                                                let _ = this
                                                    .cmd_tx
                                                    .send(UiCmd::SetPlanMode(id, true));
                                            }
                                        }
                                    }
                                    "screenshot" => {
                                        this.screenshot_active = true;
                                        this.status = this.tr("status.screenshot").into();
                                    }
                                    "swarm" => {
                                        if !this.swarm_on {
                                            this.swarm_on = true;
                                            this.tower_on = false; this.spec_on = false; this.hello_on = false;
                                            if let Some(id) = this.selected.clone() { let _ = this.cmd_tx.send(UiCmd::SetModes(id, Some(this.swarm_on), Some(this.tower_on))); }
                                        }
                                    }
                                    "tower" => {
                                        if !this.tower_on {
                                            this.tower_on = true;
                                            this.swarm_on = false; this.spec_on = false; this.hello_on = false; if let Some(id) = this.selected.clone() { if let Some(row) = this.sessions.iter_mut().find(|s| s.id == id) { row.plan_mode = false; } }
                                            if let Some(id) = this.selected.clone() { let _ = this.cmd_tx.send(UiCmd::SetModes(id, Some(this.swarm_on), Some(this.tower_on))); }
                                        }
                                    }
                                    _ => {}
                                }
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
            attach_menu = Some(
                div()
                    .id("attach-menu")
                    .w(px(220.))
                    .rounded(px(12.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .shadow(menu_shadow.clone())
                    .flex()
                    .flex_col()
                    .py(px(4.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev, _w, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .children(items)
                    .into_any_element(),
            );
        }
        let mut perm_menu: Option<AnyElement> = None;
        if self.show_perm_menu {
            let mut items: Vec<AnyElement> = Vec::new();
            let perm_opts = crate::apps::desktop::src::renderer::components::dialogs::StartPermissionDialog::permission_options(true, self.locale());
            let modes: Vec<(String, String, String, Hsla)> = perm_opts
                .into_iter()
                .map(|o| {
                    let color = match o.value {
                        "yolo" => th.warning,
                        "auto" => th.danger,
                        _ => th.muted,
                    };
                    (o.value.to_string(), o.label, o.description, color)
                })
                .collect();
            let cur_perm = self.perm_mode.clone();
            for (ix, (mode, label, desc, color)) in modes.into_iter().enumerate() {
                let is_cur = mode == cur_perm;
                let target = sel_id.clone();
                items.push(
                    div()
                        .id(("perm-menu-item", ix))
                        .min_h(px(32.))
                        .px(px(12.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color)
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.faint)
                                .child(desc),
                        )
                        .when(is_cur, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .child(svg().path("kimi/check.svg").size(px(13.)).text_color(th.accent))
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.show_perm_menu = false;
                                if target.is_empty() {
                                    this.perm_pick_in_draft(&mode);
                                    this.perm_mode = mode.clone();
                                } else {
                                    this.perm_pick_in_session(&target, &mode);
                                    this.perm_mode = mode.clone();
                                    this.note_submit_prep_start(&target);
                                    let _ = this
                                        .cmd_tx
                                        .send(UiCmd::SetPermMode(target.clone(), mode.clone()));
                                }
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
            perm_menu = Some(
                div()
                    .id("perm-menu")
                    .w(px(300.))
                    .max_w(px(340.))
                    .rounded(px(12.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .shadow(menu_shadow.clone())
                    .flex()
                    .flex_col()
                    .py(px(4.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev, _w, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .children(items)
                    .into_any_element(),
            );
        }
        let model_menu: Option<AnyElement> = self.composer_model_menu_el(th, cx);
        let running_tip_el: Option<AnyElement> = if self.running_tip_visible {
            Some(
                div()
                    .id("running-send-tip")
                    .mb(px(8.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(12.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.sidebar_bg)
                    .child(
                        div()
                            .flex_none()
                            .child(svg().path("kimi/info.svg").size(px(13.)).text_color(th.accent))
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(t(self.locale(), "composer.running_tip_lead"))
                            .child(
                                div()
                                    .id("running-send-tip-settings")
                                    .px(px(2.))
                                    .cursor_pointer()
                                    .text_color(th.accent)
                                    .child(t(self.locale(), "composer.running_tip_settings"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.running_tip_seen = true;
                                            this.running_tip_visible = false;
                                            let mut merged_tip = read_local_json_for_init();
                                            if let Some(obj) = merged_tip.as_object_mut() {
                                                obj.insert(
                                                    "runningSteerTipSeen".to_string(),
                                                    Value::Bool(true),
                                                );
                                            }
                                            this.settings_local(
                                                "agent",
                                                "desktop-prefs.json",
                                                merged_tip,
                                                cx,
                                            );
                                            this.open_settings_section("agent", cx);
                                        }),
                                    ),
                            )
                            .child(t(self.locale(), "composer.running_tip_tail")),
                    )
                    .child(
                        div()
                            .id("running-send-tip-close")
                            .flex_none()
                            .px(px(6.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .child("×")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.running_tip_seen = true;
                                    this.running_tip_visible = false;
                                    let mut merged_tip = read_local_json_for_init();
                                    if let Some(obj) = merged_tip.as_object_mut() {
                                        obj.insert(
                                            "runningSteerTipSeen".to_string(),
                                            Value::Bool(true),
                                        );
                                    }
                                    this.settings_local(
                                        "agent",
                                        "desktop-prefs.json",
                                        merged_tip,
                                        cx,
                                    );
                                }),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };
        let card = div()
            .w_full()
            .rounded(px(16.))
            .bg(th.composer_bg)
            .border(px(1.))
            .border_color(border_color)
            .shadow(shadow_input)
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(16.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .key_context(native_composer_input_context(&self.shortcut_overrides, cx))
                            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                this.composer_key_down(event, false, window, cx);
                            }))
                            .child(
                                Textarea::new(&self.input)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            )
                            .when(
                                self.composer_expanded
                                    || self.input.read(cx).value().contains('\n'),
                                |d| {
                                    d.child(
                                div()
                                    .id("composer-expand")
                                    .absolute()
                                    .top_0()
                                    .right_0()
                                    .w(px(22.))
                                    .h(px(22.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .text_color(th.faint)
                                    .hover(|d| d.bg(th.hover).text_color(th.text))
                                    .cursor_pointer()
                                    .child(svg().path(if self.composer_expanded { "kimi/collapse.svg" } else { "kimi/expand.svg" }).size(px(12.)).text_color(th.faint))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.composer_expanded = !this.composer_expanded;
                                            cx.notify();
                                        }),
                                    ),
                                    )
                                }
                            ),
                    ),
            )
            .child(mode_confirm_el.unwrap_or_else(|| div().into_any_element()))
            .child(gate_el.unwrap_or_else(|| div().into_any_element()))
            .child(trust_el.unwrap_or_else(|| div().into_any_element()))
            .child(quit_el.unwrap_or_else(|| div().into_any_element()))
            .child(delete_confirm_el.unwrap_or_else(|| div().into_any_element()))
            .child(fu_el.unwrap_or_else(|| div().into_any_element()))
            .child(update_el.unwrap_or_else(|| div().into_any_element()))
            .child(undo_selector_el.unwrap_or_else(|| div().into_any_element()))
            .child(fb_popover_el.unwrap_or_else(|| div().into_any_element()))
            .child(login_el.unwrap_or_else(|| div().into_any_element()))
            .child(mr_el.unwrap_or_else(|| div().into_any_element()))
            .child(model_switch_el.unwrap_or_else(|| div().into_any_element()))
            .child(cache_hint_el.unwrap_or_else(|| div().into_any_element()))
            .child(rating_el.unwrap_or_else(|| div().into_any_element()))
            .child(inline_pill_chips.unwrap_or_else(|| div().into_any_element()))
            .child(skills_chips_el.unwrap_or_else(|| div().into_any_element()))
            .child(prediction_el.unwrap_or_else(|| div().into_any_element()))
            .child(lock_el.unwrap_or_else(|| div().into_any_element()))
            .child(occupied_el.unwrap_or_else(|| div().into_any_element()))
            .child(attachment_chips.unwrap_or_else(|| div().into_any_element()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .pt(px(4.))
                    .px(px(8.))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("attach-btn")
                                    .aria_expanded(self.show_attach_menu)
                                    .w(px(32.))
                                    .h(px(32.))
                                    .rounded(px(8.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(17.))
                                    .text_color(th.muted)
                                    .hover(|d| d.bg(th.hover).text_color(th.text))
                                    .cursor_pointer()
                                    .child("+")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            cx.stop_propagation();
                                            let open = !this.show_attach_menu;
                                            this.show_attach_menu = open;
                                            this.show_perm_menu = false;
                                            this.show_model_menu = false;
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("perm-pill")
                                    .role(Role::ComboBox)
                                    .aria_expanded(self.show_perm_menu)
                                    .h(px(32.))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(9.))
                                    .rounded(px(8.))
                                    .hover(|d| d.bg(th.hover))
                                    .cursor_pointer()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(perm_color)
                                            .child(perm_glyph),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(perm_color)
                                            .child(perm_label),
                                    )
                                    .child(svg().path("kimi/chevron-down.svg").size(px(11.)).text_color(th.faint))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            cx.stop_propagation();
                                            let open = !this.show_perm_menu;
                                            this.show_perm_menu = open;
                                            this.show_attach_menu = false;
                                            this.show_model_menu = false;
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .child(undo_button_el.unwrap_or_else(|| div().into_any_element()))
                            .child(plan_chip_el.unwrap_or_else(|| div().into_any_element()))
                            .child(thinking_chip_el.unwrap_or_else(|| div().into_any_element()))
                            .child(swarm_chip_el.unwrap_or_else(|| div().into_any_element()))
                            .child(tower_chip_el.unwrap_or_else(|| div().into_any_element())),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .when(self.ctx_max > 0, |group| {
                                group.child(
                                    div()
                                        .id("ctx-usage")
                                        .h(px(32.))
                                        .px(px(8.))
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .rounded(px(8.))
                                        .hover(|d| d.bg(th.hover))
                                        .cursor_pointer()
                                        .child(
                                            crate::packages::app_ui::src::components::ui::ContextRing::Props {
                                                pct: if self.ctx_max > 0 {
                                                    (self.ctx_tokens as f64 / self.ctx_max as f64) * 100.0
                                                } else {
                                                    0.0
                                                },
                                                weight: "regular".to_string(),
                                                indeterminate: false,
                                                origin: false,
                                            }
                                            .context_ring_el(
                                                div()
                                                    .w(px(14.))
                                                    .h(px(14.))
                                                    .flex_none()
                                                    .rounded_full()
                                                    .border(px(2.))
                                                    .border_color(th.accent)
                                                    .bg(th.accent_soft),
                                            ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(th.faint)
                                                .child(ctx_label.clone()),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, _w, cx| {
                                                this.open_context_panel(cx);
                                            }),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id("model-pill")
                                    .role(Role::ComboBox)
                                    .aria_expanded(self.show_model_menu)
                                    .h(px(32.))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(10.))
                                    .rounded(px(8.))
                                    .hover(|d| d.bg(th.hover))
                                    .cursor_pointer()
                                    .child(
                                        div()
                                            .max_w(px(320.))
                                            .truncate()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if pill_is_login_style {
                                                th.accent
                                            } else {
                                                th.text
                                            })
                                            .child(pill_label.clone()),
                                    )
                                    .child(svg().path("kimi/chevron-down.svg").size(px(11.)).text_color(th.faint))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, window, cx| {
                                            cx.stop_propagation();
                                            match pill_verdict {
                                                "login" => {
                                                    this.open_settings_section("account", cx)
                                                }
                                                "configure-model" => {
                                                    this.open_settings_section("providers", cx)
                                                }
                                                _ => {
                                                    if this.show_model_menu {
                                                        this.show_model_menu = false;
                                                        cx.notify();
                                                    } else {
                                                        this.open_composer_model_menu(window, cx);
                                                    }
                                                }
                                            }
                                        }),
                                    ),
                            )
                            .child(optimize_el.unwrap_or_else(|| div().into_any_element()))
                            .child(steer_button_el.unwrap_or_else(|| div().into_any_element()))
                            .child(stop_button_el.unwrap_or_else(|| div().into_any_element()))
                            .child(
                                div()
                                    .id("send-btn")
                                    .w(px(34.))
                                    .h(px(34.))
                                    .rounded(px(11.))
                                    .bg(btn_bg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(btn_fg)
                                    .when(can_send_now && !self.starting, |d| d.cursor_pointer())
                                    .when(!self.starting && can_send_now, |d| d.hover(|d| d.bg(th.send_bg_hover)))
                                    .child(btn_glyph)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, window, cx| {
                                            if this.starting {
                                                return;
                                            }
                                            if !this.has_input_text
                                                && this.pending_attachments.is_empty()
                                                && this.pending_skills.is_empty()
                                            {
                                                return;
                                            }
                                            this.do_send_with_window(window, cx)
                                        }),
                                    ),
                            ),
                    ),
            )
            .into_any_element();
        let trust_check_pending = self.ws_trust_pending_active();
        let trust_overlay_el: Option<AnyElement> = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .filter(|s| s.wt_blocks_send() || trust_check_pending)
            .map(|s_row| {
                div()
                    .id("trust-overlay")
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(12.))
                    .rounded(px(32.))
                    .bg(th.scrim)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev, _w, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px(px(16.))
                            .py(px(6.))
                            .rounded_full()
                            .border(px(1.))
                            .border_color(th.line)
                            .bg(th.bg)
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(13.))
                                    .text_color(th.accent)
                                    .child("◌"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(t(
                                        self.locale(),
                                        if s_row.wt_blocks_send() {
                                            "wt.row_invalid"
                                        } else {
                                            "workspace.trust.checking"
                                        },
                                    )),
                            ),
                    )
                    .into_any_element()
            });
        let session_stats_el = self.session_stats_bar_el(th, cx);
        let mut outer = div()
            .relative()
            .w_full()
            .child(running_tip_el.unwrap_or_else(|| div().into_any_element()))
            .child(card)
            .child(session_stats_el.unwrap_or_else(|| div().into_any_element()));
        if let Some(ov) = trust_overlay_el {
            outer = outer.child(ov);
        }
        if let Some(menu) = attach_menu {
            outer = outer.child(
                div()
                    .absolute()
                    .left_0()
                    .bottom(relative(1.))
                    .mb(px(8.))
                    .child(menu),
            );
        }
        if let Some(menu) = mention_menu {
            outer = outer.child(
                div()
                    .absolute()
                    .left_0()
                    .bottom(relative(1.))
                    .mb(px(8.))
                    .child(menu),
            );
        }
        if let Some(menu) = slash_menu {
            outer = outer.child(
                div()
                    .absolute()
                    .left_0()
                    .bottom(relative(1.))
                    .mb(px(8.))
                    .child(menu),
            );
        }
        if let Some(menu) = perm_menu {
            outer = outer.child(
                div()
                    .absolute()
                    .left_0()
                    .bottom(relative(1.))
                    .mb(px(8.))
                    .child(menu),
            );
        }
        if let Some(menu) = model_menu {
            outer = outer.child(
                div()
                    .absolute()
                    .right_0()
                    .bottom(relative(1.))
                    .mb(px(8.))
                    .child(menu),
            );
        }
        outer.into_any_element()
    }

    pub fn composer_link_title_resolver(
        fetch_title: impl FnMut(&str) -> Result<Option<String>, String> + 'static,
        now: impl FnMut() -> f64 + 'static,
    ) -> crate::packages::app_composer::src::features::link::metadata::LinkTitleResolverState {
        crate::packages::app_components::src::composer::link_title_resolver::create_composer_link_title_resolver(
            fetch_title,
            now,
        )
    }

    pub fn apply_composer_model_draft(
        draft: &crate::packages::app_components::src::composer::modelMenuDraft::ModelMenuDraft,
        options: &crate::packages::app_components::src::composer::modelMenuDraft::ApplyModelMenuDraftOptions<'_>,
    ) {
        crate::packages::app_components::src::composer::modelMenuDraft::apply_model_menu_draft(draft, options);
    }

    pub fn validate_composer_native_menu(
        options: &crate::packages::app_components::src::composer::nativeMenus::MenuRegistration,
    ) -> Result<(), &'static str> {
        crate::packages::app_components::src::composer::nativeMenus::validate_registration(options)
    }
}

pub const COMPOSER_RESTING_HEIGHT_FALLBACK_PX: f64 = 36.0;
pub const COMPOSER_MAX_REMINT_ATTEMPTS: u32 = 3;
pub const COMPOSER_PROMPT_OPTIMIZER_RETRY_TIMEOUT_MS: u64 = 300_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewAttachmentEntry {
    pub att_id: String,
    pub key: String,
    pub kind: String,
    pub name: String,
    pub path: Option<String>,
    pub media_type: Option<String>,
    pub size: u64,
    pub last_modified: Option<u64>,
    pub uploading: bool,
    pub upload_progress: Option<f64>,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub error: Option<String>,
    pub preview_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub ref_count: usize,
    pub media_ordinal: Option<usize>,
    pub purpose: Option<String>,
    pub browser_asset_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewInventoryState {
    pub ordered_ids: Vec<String>,
    pub active_ids: HashSet<String>,
    pub ref_counts: HashMap<String, usize>,
    pub resource_revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewBrowserRef {
    pub id: String,
    pub capture_id: String,
    pub comment: Option<String>,
    pub include_screenshot: bool,
    pub target_kind: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewBrowserCapture {
    pub id: String,
    pub label: String,
    pub screenshot_attachment_id: Option<String>,
    pub page_title: String,
    pub page_url: String,
    pub target_kind: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewBrowserResource {
    pub capture: ComposerViewBrowserCapture,
    pub asset_id: Option<String>,
    pub size: u64,
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewSnapshot {
    pub text: String,
    pub attachment_order: Vec<String>,
    pub attachments: Vec<ComposerViewAttachmentEntry>,
    pub browser_references: Vec<ComposerViewBrowserRef>,
    pub browser_captures: Vec<ComposerViewBrowserCapture>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewModel {
    pub id: String,
    pub model: String,
    pub display_name: Option<String>,
    pub provider: String,
    pub support_efforts: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewToolMedia {
    pub kind: String,
    pub url: String,
    pub name: String,
    pub mime_type: Option<String>,
    pub bytes: u64,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewMentionEntry {
    pub kind: String,
    pub name: String,
    pub path: Option<String>,
    pub capture_id: Option<String>,
    pub att_id: Option<String>,
    pub attachment_kind: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewAddItem {
    pub id: String,
    pub icon: String,
    pub name_key: String,
    pub desc_key: Option<String>,
    pub shortcut_keys: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewSubmitDecision {
    pub kind: String,
    pub cmd: Option<String>,
    pub mode: Option<String>,
    pub plugin_id: Option<String>,
    pub command_name: Option<String>,
    pub args: Option<String>,
    pub skill_name: Option<String>,
    pub skill_path: Option<String>,
    pub target: Option<String>,
    pub leave: bool,
    pub text: String,
    pub restore_text: String,
    pub edit_text: String,
    pub history_text: String,
    pub attachments: Vec<ComposerViewAttachmentEntry>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewPromptOptimizeState {
    pub phase: String,
    pub original: String,
    pub rewritten: String,
    pub origin_scope: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewShellRunState {
    pub command_id: String,
    pub command: String,
    pub status: String,
    pub stdout: String,
    pub stderr: String,
    pub is_error: bool,
    pub backgrounded: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewScrollThumb {
    pub top: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerViewProps {
    pub is_side_chat: bool,
    pub is_mobile: bool,
    pub submit_disabled: bool,
    pub defer_submit_reset: bool,
    pub session_submit_blocked_reason: Option<String>,
    pub session_id: Option<String>,
    pub draft_scope_key: Option<String>,
    pub active_workspace_id: Option<String>,
    pub visible_workspace_host_id: Option<String>,
    pub running: bool,
    pub working: bool,
    pub starting: bool,
    pub running_send_mode: String,
    pub goal_mode: bool,
    pub goal_active: bool,
    pub plan_mode: bool,
    pub plan_armed: bool,
    pub swarm_mode: bool,
    pub tower_mode: bool,
    pub tower_experiment_enabled: bool,
    pub tower_available: bool,
    pub plan_enabled: bool,
    pub swarm_enabled: bool,
    pub goal_enabled: bool,
    pub has_upload: bool,
    pub has_capture_screenshot: bool,
    pub screenshot_shortcut_keys: Vec<String>,
    pub current_model_id: Option<String>,
    pub thinking_level: String,
    pub permission: String,
    pub ctx_used: u64,
    pub ctx_max: u64,
    pub models: Vec<ComposerViewModel>,
    pub recent_model_ids: Vec<String>,
    pub host_setup_id: Option<String>,
    pub prompt_prediction_available: bool,
    pub prompt_prediction_id: Option<String>,
    pub prompt_prediction_text: Option<String>,
    pub prompt_optimizer_timeout_ms: Option<u64>,
    pub queue_len: usize,
    pub locale: String,
}

pub trait ComposerViewHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn notify(&mut self, _severity: &str, _title: &str) {}
    fn open_agent_settings(&mut self, _is_mobile: bool) {}
    fn open_host_settings(&mut self, _host_id: &str) {}
    fn emit_submit(&mut self, _payload: Value) {}
    fn emit_steer(&mut self, _payload: Value) {}
    fn emit_steer_queued(&mut self, _index: usize) {}
    fn emit_command(&mut self, _payload: Value) {}
    fn emit_focus_goal(&mut self) {}
    fn before_submit(&mut self) -> bool {
        true
    }
    fn toggle_goal_mode(&mut self) {}
    fn toggle_plan_mode(&mut self) {}
    fn toggle_swarm_mode(&mut self) {}
    fn toggle_tower_mode(&mut self) {}
    fn set_permission(&mut self, _mode: &str) {}
    fn select_model(&mut self, _model_id: &str) {}
    fn set_thinking(&mut self, _level: &str) {}
    fn save_model_selection(&mut self, _model_id: &str) {}
    fn set_session_model(&mut self, _session_id: &str, _model_id: &str, _level: &str) {}
    fn update_default_model(&mut self, _model_id: &str) -> bool {
        true
    }
    fn refresh_all_providers(&mut self) {}
    fn load_draft_attachments(&self, _scope: &str) -> Vec<ComposerViewAttachmentEntry> {
        Vec::new()
    }
    fn save_draft_attachments(&mut self, _scope: &str, _entries: &[ComposerViewAttachmentEntry]) {}
    fn load_draft_snapshot(&self, _scope: &str) -> Option<ComposerViewSnapshot> {
        None
    }
    fn save_draft_snapshot(&mut self, _scope: &str, _snapshot: &ComposerViewSnapshot) {}
    fn clear_draft(&mut self) {}
    fn history_push(&mut self, _text: &str, _snapshot: Option<&ComposerViewSnapshot>) {}
    fn history_reset_browsing(&mut self) {}
    fn history_restore_draft(&mut self, _sid: Option<&str>) {}
    fn history_is_browsing(&self) -> bool {
        false
    }
    fn history_can_recall_older(&self) -> bool {
        false
    }
    fn history_recall_older(&mut self) {}
    fn history_recall_newer(&mut self) {}
    fn editor_focus(&mut self) {}
    fn editor_set_text(&mut self, _text: &str) {}
    fn editor_insert_newline(&mut self) {}
    fn editor_insert_quote(&mut self, _quote: &str, _comment: Option<&str>, _source: Option<&str>) {}
    fn editor_replace_range(&mut self, _start: usize, _end: usize, _value: &str) {}
    fn editor_get_snapshot(&self) -> ComposerViewSnapshot {
        ComposerViewSnapshot::default()
    }
    fn editor_set_snapshot(&mut self, _snapshot: &ComposerViewSnapshot) {}
    fn open_file_picker(&mut self) {}
    fn capture_screenshot(&mut self) {}
    fn configure_screenshot_shortcut(&mut self) {}
    fn upload_media(&mut self, _name: &str, _size: u64) -> Option<(String, String)> {
        None
    }
    fn read_remote_blob(&mut self, _session_id: &str, _file_id: &str) -> Option<Vec<u8>> {
        None
    }
    fn create_video_thumbnail(&mut self, _att_id: &str) -> Option<String> {
        None
    }
    fn fetch_context_summary(&mut self, _session_id: &str) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn activate_plugin_command(&mut self, _plugin_id: &str, _cmd: &str, _args: &str) -> Result<(), String> {
        Ok(())
    }
    fn accept_prompt_prediction(&mut self, _key: &str) -> Option<String> {
        None
    }
    fn optimize_prompt(&mut self, _text: &str, _timeout_ms: Option<u64>) -> Result<String, String> {
        Ok(_text.to_string())
    }
    fn run_shell_command(&mut self, _command: &str, _command_id: &str) -> Result<(String, String, bool, bool), String> {
        Ok((String::new(), String::new(), false, false))
    }
    fn cancel_shell_command(&mut self, _command_id: &str) {}
    fn open_browser_details(&mut self, _reference: &ComposerViewBrowserRef, _capture: &ComposerViewBrowserCapture) {}
    fn edit_browser_reference(&mut self, _reference: &ComposerViewBrowserRef, _capture: &ComposerViewBrowserCapture) -> Option<(Option<String>, bool, bool, bool)> {
        None
    }
    fn locate_browser_capture(&mut self, _capture: &ComposerViewBrowserCapture) -> bool {
        true
    }
    fn recover_browser_screenshot(&mut self, _att_id: &str, _retry: bool) -> bool {
        false
    }
    fn measure_text_width(&self, text: &str, font_size: f64) -> f64 {
        text.chars().count() as f64 * font_size * 0.55
    }
    fn viewport_bounds(&self) -> (f64, f64, f64, f64) {
        (0.0, 0.0, 1280.0, 800.0)
    }
    fn now_ms(&self) -> u64 {
        0
    }
}

#[derive(Default)]
pub struct DesktopComposerViewHost {
    pub notifications: Vec<(String, String)>,
}

impl ComposerViewHost for DesktopComposerViewHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn notify(&mut self, severity: &str, title: &str) {
        self.notifications.push((severity.to_string(), title.to_string()));
    }
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

pub struct ComposerViewController {
    pub props: ComposerViewProps,
    pub text: String,
    pub editor_session_scope: String,
    pub inventory_ready: bool,
    pub attachment_entries: Vec<ComposerViewAttachmentEntry>,
    pub attachment_inventory: ComposerViewInventoryState,
    pub browser_references: Vec<ComposerViewBrowserRef>,
    pub browser_captures: Vec<ComposerViewBrowserCapture>,
    pub pending_document_snapshot: Option<ComposerViewSnapshot>,
    pub pending_seed_entries: Option<Vec<ComposerViewAttachmentEntry>>,
    pub pending_file_adoptions: Vec<ComposerViewAttachmentEntry>,
    pub history_entry_snapshot: Option<Vec<ComposerViewAttachmentEntry>>,
    pub preview_attachment_id: Option<String>,
    pub mobile_prediction_dismissed_id: Option<String>,
    pub expanded: bool,
    pub is_grown: bool,
    pub is_composing_text: bool,
    pub composition_end_timer_active: bool,
    pub slash_open: bool,
    pub slash_active: usize,
    pub slash_items_count: usize,
    pub slash_query: String,
    pub mention_open: bool,
    pub mention_active: usize,
    pub mention_items_count: usize,
    pub mention_loading: bool,
    pub mention_session_menu_open: bool,
    pub mention_query: String,
    pub dropdown_open: bool,
    pub perm_dropdown_open: bool,
    pub add_menu_open: bool,
    pub ctx_card_open: bool,
    pub ctx_card_pinned: bool,
    pub ctx_hover_close_timer_active: bool,
    pub ctx_snapshot: Option<Value>,
    pub ctx_loading: bool,
    pub ctx_error: String,
    pub ctx_fetch_token: u64,
    pub ctx_card_left: String,
    pub ctx_card_max_width: String,
    pub ctx_card_max_height: String,
    pub ctx_card_drop_down: bool,
    pub add_thumb: Option<ComposerViewScrollThumb>,
    pub model_menu_right: String,
    pub web_model_menu_max_height: f64,
    pub permission_description_width: String,
    pub permission_menu_left: String,
    pub permission_menu_max_width: String,
    pub permission_menu_max_height: String,
    pub perm_menu_drop_down: bool,
    pub menu_provider: String,
    pub recent_models_snapshot: Vec<ComposerViewModel>,
    pub provider_models_snapshot: Vec<ComposerViewModel>,
    pub menu_draft_model_id: Option<String>,
    pub menu_draft_effort_segment: Option<String>,
    pub menu_selection_picked: bool,
    pub menu_opened_session_id: Option<String>,
    pub menu_target_session_id: Option<String>,
    pub menu_opened_in_sheet: bool,
    pub discard_menu_draft_on_close: bool,
    pub toolbar_labels_collapsed: bool,
    pub model_pill_collapsed: bool,
    pub model_pill_gone: bool,
    pub labels_collapsed_at: f64,
    pub model_collapsed_at: f64,
    pub model_gone_at: f64,
    pub prompt_optimize_state: Option<ComposerViewPromptOptimizeState>,
    pub prompt_optimize_request_seq: u64,
    pub shell_run: Option<ComposerViewShellRunState>,
    pub remint_inflight: HashSet<String>,
    pub remint_failures: HashMap<String, u32>,
    pub remint_retry_scheduled: HashSet<String>,
    pub viewport_listeners_attached: bool,
    pub menu_measure_scheduled: bool,
    pub doc_click_listener_attached: bool,
    pub caret_start: usize,
    pub caret_end: usize,
    pub seq_counter: u64,
}

impl ComposerViewController {
    pub fn new(props: ComposerViewProps) -> Self {
        let scope = props
            .draft_scope_key
            .clone()
            .or_else(|| props.session_id.clone())
            .unwrap_or_else(|| "default".to_string());
        Self {
            props,
            text: String::new(),
            editor_session_scope: scope,
            inventory_ready: false,
            attachment_entries: Vec::new(),
            attachment_inventory: ComposerViewInventoryState::default(),
            browser_references: Vec::new(),
            browser_captures: Vec::new(),
            pending_document_snapshot: None,
            pending_seed_entries: None,
            pending_file_adoptions: Vec::new(),
            history_entry_snapshot: None,
            preview_attachment_id: None,
            mobile_prediction_dismissed_id: None,
            expanded: false,
            is_grown: false,
            is_composing_text: false,
            composition_end_timer_active: false,
            slash_open: false,
            slash_active: 0,
            slash_items_count: 0,
            slash_query: String::new(),
            mention_open: false,
            mention_active: 0,
            mention_items_count: 0,
            mention_loading: false,
            mention_session_menu_open: false,
            mention_query: String::new(),
            dropdown_open: false,
            perm_dropdown_open: false,
            add_menu_open: false,
            ctx_card_open: false,
            ctx_card_pinned: false,
            ctx_hover_close_timer_active: false,
            ctx_snapshot: None,
            ctx_loading: false,
            ctx_error: String::new(),
            ctx_fetch_token: 0,
            ctx_card_left: String::new(),
            ctx_card_max_width: String::new(),
            ctx_card_max_height: String::new(),
            ctx_card_drop_down: false,
            add_thumb: None,
            model_menu_right: String::new(),
            web_model_menu_max_height: 480.0,
            permission_description_width: String::new(),
            permission_menu_left: String::new(),
            permission_menu_max_width: String::new(),
            permission_menu_max_height: String::new(),
            perm_menu_drop_down: false,
            menu_provider: String::new(),
            recent_models_snapshot: Vec::new(),
            provider_models_snapshot: Vec::new(),
            menu_draft_model_id: None,
            menu_draft_effort_segment: None,
            menu_selection_picked: false,
            menu_opened_session_id: None,
            menu_target_session_id: None,
            menu_opened_in_sheet: false,
            discard_menu_draft_on_close: false,
            toolbar_labels_collapsed: false,
            model_pill_collapsed: false,
            model_pill_gone: false,
            labels_collapsed_at: 0.0,
            model_collapsed_at: 0.0,
            model_gone_at: 0.0,
            prompt_optimize_state: None,
            prompt_optimize_request_seq: 0,
            shell_run: None,
            remint_inflight: HashSet::new(),
            remint_failures: HashMap::new(),
            remint_retry_scheduled: HashSet::new(),
            viewport_listeners_attached: false,
            menu_measure_scheduled: false,
            doc_click_listener_attached: false,
            caret_start: 0,
            caret_end: 0,
            seq_counter: 0,
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.seq_counter += 1;
        format!("{prefix}_{}", self.seq_counter)
    }

    fn plan_on(&self) -> bool {
        self.props.plan_armed || self.props.plan_mode
    }

    fn work_mode(&self) -> Option<&'static str> {
        if self.props.is_side_chat {
            None
        } else if self.props.goal_mode {
            Some("goal")
        } else if self.props.plan_armed {
            Some("plan")
        } else {
            None
        }
    }

    fn shell_command_text(&self) -> Option<&str> {
        if self.props.is_side_chat {
            return None;
        }
        self.text.strip_prefix('!')
    }

    fn any_menu_open(&self) -> bool {
        self.dropdown_open || self.perm_dropdown_open || self.add_menu_open || self.ctx_card_open
    }

    fn sync_doc_click_listener(&mut self) {
        self.doc_click_listener_attached = self.any_menu_open();
    }

    // 1. openRunningSendSettings
    pub fn open_running_send_settings(&self, host: &mut dyn ComposerViewHost) {
        host.open_agent_settings(self.props.is_mobile);
    }

    // 2. attachmentScope
    pub fn attachment_scope(&self, sid: Option<&str>) -> String {
        sid.or(self.props.draft_scope_key.as_deref())
            .or(self.props.session_id.as_deref())
            .unwrap_or("default")
            .to_string()
    }

    // 3. referenceNameForAttachment
    pub fn reference_name_for_attachment(&self, host: &dyn ComposerViewHost, entry: &ComposerViewAttachmentEntry) -> String {
        if !entry.name.is_empty() {
            return entry.name.clone();
        }
        let base = if entry.kind == "video" {
            host.translate("composer.attachmentVideo")
        } else {
            host.translate("composer.attachmentImage")
        };
        match entry.media_ordinal {
            Some(ord) => format!("{base} {ord}"),
            None => base,
        }
    }

    // 4. entryPreviewMedia
    pub fn entry_preview_media(entry: &ComposerViewAttachmentEntry) -> ComposerViewToolMedia {
        let local = entry
            .preview_url
            .as_deref()
            .map(|u| u.starts_with("blob:"))
            .unwrap_or(false);
        ComposerViewToolMedia {
            kind: entry.kind.clone(),
            url: entry.preview_url.clone().unwrap_or_default(),
            name: entry.name.clone(),
            mime_type: entry.media_type.clone(),
            bytes: entry.size,
            file_id: if local { None } else { entry.file_id.clone() },
            session_id: if local { None } else { entry.session_id.clone() },
        }
    }

    // 5. openMediaAttachment
    pub fn open_media_attachment(&mut self, att_id: &str) {
        self.preview_attachment_id = Some(att_id.to_string());
    }

    // 6. closeMediaAttachment
    pub fn close_media_attachment(&mut self) {
        self.preview_attachment_id = None;
    }

    // 7. removeMediaAttachment
    pub fn remove_media_attachment(&mut self, att_id: &str) {
        if self.preview_attachment_id.as_deref() == Some(att_id) {
            self.close_media_attachment();
        }
        self.attachment_inventory.active_ids.remove(att_id);
        self.attachment_inventory.ordered_ids.retain(|id| id != att_id);
        self.attachment_entries.retain(|e| e.att_id != att_id);
    }

    // 8. reorderMediaAttachment
    pub fn reorder_media_attachment(&mut self, att_id: &str, to: usize) {
        let Some(from) = self.attachment_inventory.ordered_ids.iter().position(|id| id == att_id) else {
            return;
        };
        let id = self.attachment_inventory.ordered_ids.remove(from);
        let target = to.min(self.attachment_inventory.ordered_ids.len());
        self.attachment_inventory.ordered_ids.insert(target, id);
    }

    // 9. mentionMediaAttachment
    pub fn mention_media_attachment(&mut self, host: &mut dyn ComposerViewHost, entry: &ComposerViewAttachmentEntry) {
        let name = self.reference_name_for_attachment(host, entry);
        let token = format!("@[{name}](att:{})", entry.att_id);
        self.text.push_str(&token);
        host.editor_set_text(&self.text);
    }

    // 10. bindAttachmentStore
    pub fn bind_attachment_store(&mut self, host: &mut dyn ComposerViewHost, sid: Option<&str>) -> Vec<ComposerViewAttachmentEntry> {
        let scope = self.attachment_scope(sid);
        let entries = host
            .load_draft_snapshot(&scope)
            .map(|s| s.attachments)
            .unwrap_or_else(|| host.load_draft_attachments(&scope));
        self.attachment_entries = entries.clone();
        if self.inventory_ready {
            host.save_draft_attachments(&scope, &self.attachment_entries);
        }
        entries
    }

    // 11. resetHistoryBrowse
    pub fn reset_history_browse(&mut self, host: &mut dyn ComposerViewHost) {
        host.history_reset_browsing();
        self.history_entry_snapshot = None;
    }

    // 12. restoreBrowsingDraftForDeparture
    pub fn restore_browsing_draft_for_departure(&mut self, host: &mut dyn ComposerViewHost, sid: Option<&str>) {
        host.history_restore_draft(sid);
        if let Some(entries) = self.history_entry_snapshot.take() {
            let scope = self.attachment_scope(sid);
            host.save_draft_attachments(&scope, &entries);
        }
    }

    // 13. handleInventoryChange
    pub fn handle_inventory_change(&mut self, inventory: ComposerViewInventoryState) {
        if self.editor_session_scope != self.attachment_scope(None) {
            return;
        }
        let mut ord = 0usize;
        for id in &inventory.ordered_ids {
            if let Some(entry) = self.attachment_entries.iter_mut().find(|e| &e.att_id == id) {
                entry.ref_count = inventory.ref_counts.get(id).copied().unwrap_or(0);
                if (entry.kind == "image" || entry.kind == "video")
                    && entry.purpose.as_deref() != Some("browser-screenshot")
                {
                    ord += 1;
                    entry.media_ordinal = Some(ord);
                }
            }
        }
        self.attachment_inventory = inventory;
    }

    // 14. upsertEditorAttachmentEntry
    pub fn upsert_editor_attachment_entry(&mut self, host: &mut dyn ComposerViewHost, entry: ComposerViewAttachmentEntry) {
        let dest_sid = self.props.draft_scope_key.as_deref().or(self.props.session_id.as_deref());
        let foreign = entry.session_id.is_some()
            && entry.session_id.as_deref() != dest_sid
            && entry.file_id.is_some();
        let mut stored = entry.clone();
        if foreign {
            let src_sid = entry.session_id.clone().unwrap_or_default();
            let src_fid = entry.file_id.clone().unwrap_or_default();
            stored.uploading = true;
            stored.file_id = None;
            stored.session_id = None;
            stored.error = None;
            stored.preview_url = None;
            if let Some(bytes) = host.read_remote_blob(&src_sid, &src_fid) {
                stored.size = bytes.len() as u64;
                if let Some((new_fid, mime)) = host.upload_media(&stored.name, stored.size) {
                    stored.file_id = Some(new_fid);
                    stored.media_type = Some(mime);
                    stored.uploading = false;
                } else {
                    stored.uploading = false;
                    stored.error = Some("upload-interrupted".to_string());
                }
            } else {
                stored.uploading = false;
                stored.error = Some("upload-interrupted".to_string());
            }
        }
        if let Some(existing) = self.attachment_entries.iter_mut().find(|e| e.att_id == stored.att_id) {
            *existing = stored;
        } else {
            self.attachment_entries.push(stored);
        }
    }

    // 15. clearDraftAttachments
    pub fn clear_draft_attachments(&mut self, host: &mut dyn ComposerViewHost) {
        let scope = self.attachment_scope(None);
        host.save_draft_attachments(&scope, &[]);
        self.attachment_entries.clear();
        self.attachment_inventory = ComposerViewInventoryState::default();
        self.text.clear();
        host.editor_set_text("");
    }

    // 16. refreshBrowserReferences
    pub fn refresh_browser_references(&mut self, host: &dyn ComposerViewHost) {
        let snap = host.editor_get_snapshot();
        self.browser_captures = snap.browser_captures;
        self.browser_references = snap.browser_references;
    }

    // 17. showBrowserReference
    pub fn show_browser_reference(&mut self, host: &mut dyn ComposerViewHost, id: &str) -> bool {
        let Some(reference) = self.browser_references.iter().find(|r| r.id == id).cloned() else {
            host.notify("warning", &host.translate("browserReference.missing"));
            return false;
        };
        let Some(capture) = self.browser_captures.iter().find(|c| c.id == reference.capture_id).cloned() else {
            host.notify("warning", &host.translate("browserReference.missing"));
            return false;
        };
        let result = host.edit_browser_reference(&reference, &capture);
        let Some((comment, include_screenshot, retry_screenshot, locate)) = result else {
            host.open_browser_details(&reference, &capture);
            return true;
        };
        if let Some(r) = self.browser_references.iter_mut().find(|r| r.id == id) {
            r.comment = comment;
            r.include_screenshot = include_screenshot;
        }
        if retry_screenshot {
            if let Some(att_id) = capture.screenshot_attachment_id.as_deref() {
                self.recover_browser_screenshot(host, att_id, true);
            }
        }
        if locate && !host.locate_browser_capture(&capture) {
            host.notify("warning", &host.translate("browserReference.stale"));
            return false;
        }
        true
    }

    // 18. acceptBrowserCapture
    pub fn accept_browser_capture(
        &mut self,
        host: &mut dyn ComposerViewHost,
        resource: ComposerViewBrowserResource,
        comment: &str,
        include_screenshot: bool,
    ) -> bool {
        if resource.capture.screenshot_attachment_id.is_some() && resource.asset_id.is_none() {
            return false;
        }
        let mut capture = resource.capture;
        if let Some(asset_id) = resource.asset_id {
            let att_id = self.next_id("att");
            let entry = ComposerViewAttachmentEntry {
                att_id: att_id.clone(),
                key: format!("blob:{att_id}"),
                kind: "image".to_string(),
                name: format!("browser-{asset_id}.png"),
                media_type: Some("image/png".to_string()),
                size: resource.size,
                uploading: true,
                purpose: Some("browser-screenshot".to_string()),
                browser_asset_id: Some(asset_id),
                thumbnail_url: resource.thumbnail,
                ..Default::default()
            };
            capture.screenshot_attachment_id = Some(att_id);
            self.attachment_entries.push(entry);
        }
        let br_id = self.next_id("br");
        self.browser_captures.push(capture.clone());
        self.browser_references.push(ComposerViewBrowserRef {
            id: br_id,
            capture_id: capture.id,
            comment: if comment.is_empty() { None } else { Some(comment.to_string()) },
            include_screenshot: capture.target_kind == "region" || include_screenshot,
            target_kind: capture.target_kind,
        });
        host.editor_focus();
        true
    }

    // 19. restoreSessionState
    pub fn restore_session_state(&mut self, host: &mut dyn ComposerViewHost, sid: Option<&str>) {
        self.inventory_ready = false;
        self.attachment_inventory = ComposerViewInventoryState::default();
        let scope = self.attachment_scope(sid);
        let _entries = self.bind_attachment_store(host, sid);
        if let Some(snap) = host.load_draft_snapshot(&scope) {
            self.text = snap.text.clone();
            host.editor_set_snapshot(&snap);
        } else {
            host.editor_set_text(&self.text);
        }
        self.editor_session_scope = scope;
        self.inventory_ready = true;
        self.refresh_browser_references(host);
        self.remint_media_previews(host);
    }

    // 20. toggleExpand
    pub fn toggle_expand(&mut self, host: &mut dyn ComposerViewHost, scroll_height: f64, min_height: f64) {
        self.expanded = !self.expanded;
        self.recompute_grown(scroll_height, min_height);
        host.editor_focus();
    }

    // 21. collapseAndRefit
    pub fn collapse_and_refit(&mut self, scroll_height: f64, min_height: f64) {
        if !self.expanded {
            return;
        }
        self.expanded = false;
        self.recompute_grown(scroll_height, min_height);
    }

    // 22. restingHeightPx
    pub fn resting_height_px(min_height: f64) -> f64 {
        if min_height.is_finite() && min_height > 0.0 {
            min_height
        } else {
            COMPOSER_RESTING_HEIGHT_FALLBACK_PX
        }
    }

    // 23. recomputeGrown
    pub fn recompute_grown(&mut self, scroll_height: f64, min_height: f64) {
        self.is_grown = scroll_height > Self::resting_height_px(min_height);
    }

    // 24. armPlanMode
    pub fn arm_plan_mode(&mut self, host: &mut dyn ComposerViewHost) {
        if self.plan_on() {
            return;
        }
        if self.props.goal_mode {
            host.toggle_goal_mode();
            self.props.goal_mode = false;
        }
        host.toggle_plan_mode();
        self.props.plan_armed = true;
    }

    // 25. armGoalMode
    pub fn arm_goal_mode(&mut self, host: &mut dyn ComposerViewHost) {
        if self.props.goal_active {
            host.emit_focus_goal();
            return;
        }
        if self.props.goal_mode {
            return;
        }
        if self.plan_on() {
            host.toggle_plan_mode();
            self.props.plan_armed = false;
            self.props.plan_mode = false;
        }
        host.toggle_goal_mode();
        self.props.goal_mode = true;
    }

    // 26. insertMentionEntry
    pub fn insert_mention_entry(&mut self, host: &mut dyn ComposerViewHost, entry: &ComposerViewMentionEntry, start: usize, end: usize) {
        let replacement = match entry.kind.as_str() {
            "browser" => format!("@[browser:{}]", entry.capture_id.as_deref().unwrap_or("")),
            "attachment" => format!("@[{}](att:{})", entry.name, entry.att_id.as_deref().unwrap_or("")),
            "skill" => format!("@skill:{} ", entry.name),
            _ => format!("@{} ", entry.path.as_deref().unwrap_or(&entry.name)),
        };
        host.editor_replace_range(start, end, &replacement);
    }

    // 27. onSlashSheetClose
    pub fn on_slash_sheet_close(&mut self) {
        self.slash_open = false;
    }

    // 28. onMentionSheetClose
    pub fn on_mention_sheet_close(&mut self) {
        self.mention_open = false;
    }

    // 29. onAddSheetClose
    pub fn on_add_sheet_close(&mut self) {
        self.close_add_menu();
    }

    // 30. onTokenMenuOutsidePointerDown
    pub fn on_token_menu_outside_pointer_down(&mut self, inside_editor_or_menu: bool) {
        if inside_editor_or_menu {
            return;
        }
        self.slash_open = false;
        self.mention_open = false;
    }

    // 31. onEditorSelectionChange
    pub fn on_editor_selection_change(&mut self, start: usize, end: usize) {
        self.caret_start = start;
        self.caret_end = end;
    }

    // 32. handleEditorBlur
    pub fn handle_editor_blur(&mut self) {
        if self.props.is_mobile && (self.slash_open || self.mention_open) {
            return;
        }
        self.slash_open = false;
        self.mention_open = false;
    }

    // 33. handleInput
    pub fn handle_input(&mut self, host: &mut dyn ComposerViewHost) {
        self.reset_history_browse(host);
        if self.slash_open || self.mention_open || self.add_menu_open {
            self.close_add_menu();
        }
    }

    // 34. insertFolderPaths
    pub fn insert_folder_paths(&mut self, host: &mut dyn ComposerViewHost, paths: &[String]) {
        self.reset_history_browse(host);
        if self.props.visible_workspace_host_id.is_some() {
            host.notify("warning", &host.translate("composer.localFolderOnRemote"));
            return;
        }
        for path in paths {
            let att_id = self.next_id("folder");
            let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
            self.attachment_entries.push(ComposerViewAttachmentEntry {
                att_id,
                key: format!("folder:{path}"),
                kind: "folder".to_string(),
                name,
                path: Some(path.clone()),
                ..Default::default()
            });
        }
        self.slash_open = false;
        self.mention_open = false;
    }

    // 35. insertPathMention
    pub fn insert_path_mention(&mut self, host: &mut dyn ComposerViewHost, path: &str, kind: &str) {
        self.reset_history_browse(host);
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let entry = ComposerViewMentionEntry {
            kind: kind.to_string(),
            name: name.to_string(),
            path: Some(path.to_string()),
            ..Default::default()
        };
        let pos = self.caret_start.min(self.text.len());
        self.insert_mention_entry(host, &entry, pos, pos);
        self.slash_open = false;
        self.mention_open = false;
        host.editor_focus();
    }

    // 36. drivePillUpload
    pub fn drive_pill_upload(&mut self, host: &mut dyn ComposerViewHost, sid: Option<&str>, att_id: &str, name: &str, size: u64) -> bool {
        match host.upload_media(name, size) {
            Some((file_id, mime)) => {
                self.patch_pill_entry(host, sid, att_id, Some(file_id), Some(mime), false, None);
                true
            }
            None => {
                self.patch_pill_entry(host, sid, att_id, None, None, false, Some("upload-failed".to_string()));
                false
            }
        }
    }

    // 37. mintVideoThumbnail
    pub fn mint_video_thumbnail(&mut self, host: &mut dyn ComposerViewHost, att_id: &str) -> Option<String> {
        let url = host.create_video_thumbnail(att_id)?;
        if let Some(entry) = self.attachment_entries.iter_mut().find(|e| e.att_id == att_id && e.kind == "video") {
            entry.thumbnail_url = Some(url.clone());
        }
        Some(url)
    }

    // 38. insertFileAttachments
    pub fn insert_file_attachments(
        &mut self,
        host: &mut dyn ComposerViewHost,
        files: &[(String, u64, Option<String>, Option<String>)],
    ) -> Vec<bool> {
        if !self.props.has_upload {
            return files.iter().map(|_| false).collect();
        }
        let mut results = Vec::with_capacity(files.len());
        for (name, size, path, media_type) in files {
            let kind = match media_type.as_deref() {
                Some(m) if m.starts_with("image/") => "image",
                Some(m) if m.starts_with("video/") => "video",
                _ => "file",
            };
            let att_id = self.next_id("att");
            let entry = ComposerViewAttachmentEntry {
                att_id: att_id.clone(),
                key: format!("file:{name}:{size}"),
                kind: kind.to_string(),
                name: name.clone(),
                path: path.clone(),
                media_type: media_type.clone(),
                size: *size,
                uploading: true,
                ..Default::default()
            };
            self.attachment_inventory.ordered_ids.push(att_id.clone());
            self.attachment_inventory.active_ids.insert(att_id.clone());
            self.attachment_entries.push(entry);
            if kind == "video" {
                let _ = self.mint_video_thumbnail(host, &att_id);
            }
            let sid = self.props.draft_scope_key.clone().or_else(|| self.props.session_id.clone());
            let _ = self.drive_pill_upload(host, sid.as_deref(), &att_id, name, *size);
            results.push(true);
        }
        results
    }

    // 39. insertFileAttachment
    pub fn insert_file_attachment(
        &mut self,
        host: &mut dyn ComposerViewHost,
        name: &str,
        size: u64,
        path: Option<&str>,
        media_type: Option<&str>,
    ) -> bool {
        let files = [(name.to_string(), size, path.map(str::to_string), media_type.map(str::to_string))];
        self.insert_file_attachments(host, &files).first().copied().unwrap_or(false)
    }

    // 40. readRemoteBrowserScreenshot
    pub fn read_remote_browser_screenshot(&self, host: &mut dyn ComposerViewHost, session_id: &str, file_id: &str) -> Option<Vec<u8>> {
        host.read_remote_blob(session_id, file_id)
    }

    // 41. recoverBrowserScreenshot
    pub fn recover_browser_screenshot(&mut self, host: &mut dyn ComposerViewHost, att_id: &str, retry: bool) -> bool {
        host.recover_browser_screenshot(att_id, retry)
    }

    // 42. recoverOnlineMedia
    pub fn recover_online_media(&mut self, host: &mut dyn ComposerViewHost) {
        self.remint_failures.clear();
        self.remint_media_previews(host);
    }

    // 43. insertScreenshotAnnotation
    pub fn insert_screenshot_annotation(&mut self, host: &mut dyn ComposerViewHost, name: &str, size: u64, comment: &str) -> bool {
        if !self.props.has_upload {
            return false;
        }
        let ok = self.insert_file_attachment(host, name, size, None, Some("image/png"));
        if ok && !comment.is_empty() {
            if !self.text.is_empty() && !self.text.ends_with(' ') {
                self.text.push(' ');
            }
            self.text.push_str(comment);
            host.editor_set_text(&self.text);
        }
        ok
    }

    // 44. scheduleRemintRetry
    pub fn schedule_remint_retry(&mut self, inflight_key: &str) -> bool {
        let failures = self.remint_failures.get(inflight_key).copied().unwrap_or(0) + 1;
        if failures >= COMPOSER_MAX_REMINT_ATTEMPTS {
            self.remint_failures.remove(inflight_key);
            return false;
        }
        self.remint_failures.insert(inflight_key.to_string(), failures);
        self.remint_retry_scheduled.insert(inflight_key.to_string());
        true
    }

    // 45. remintMediaPreviews
    pub fn remint_media_previews(&mut self, host: &mut dyn ComposerViewHost) {
        let scope = self.attachment_scope(None);
        let active = self.attachment_inventory.active_ids.clone();
        let candidates: Vec<(String, String, Option<String>, String, Option<String>)> = self
            .attachment_entries
            .iter()
            .filter(|e| active.contains(&e.att_id))
            .map(|e| (e.att_id.clone(), e.kind.clone(), e.file_id.clone(), e.session_id.clone().unwrap_or_default(), e.purpose.clone()))
            .collect();
        for (att_id, kind, file_id, res_sid, purpose) in candidates {
            if purpose.as_deref() == Some("browser-screenshot") && file_id.is_none() {
                self.recover_browser_screenshot(host, &att_id, false);
                continue;
            }
            let Some(fid) = file_id else {
                continue;
            };
            let key = format!("{scope} {res_sid} {att_id} {fid}");
            if !self.remint_inflight.insert(key.clone()) {
                continue;
            }
            if kind == "video" {
                let _ = self.mint_video_thumbnail(host, &att_id);
            }
            self.remint_failures.remove(&key);
            self.remint_inflight.remove(&key);
        }
    }

    // 46. adoptFileAttachment
    pub fn adopt_file_attachment(&mut self, host: &mut dyn ComposerViewHost, att: ComposerViewAttachmentEntry, ready: bool) {
        if att.file_id.is_none() {
            return;
        }
        if !ready {
            self.pending_file_adoptions.push(att);
            return;
        }
        self.reset_history_browse(host);
        self.attachment_entries.push(att);
    }

    // 47. adoptMediaAttachment
    pub fn adopt_media_attachment(&mut self, host: &mut dyn ComposerViewHost, mut att: ComposerViewAttachmentEntry) {
        if att.file_id.is_none() {
            return;
        }
        host.history_reset_browsing();
        att.kind = if att.kind == "video" { "video".to_string() } else { "image".to_string() };
        self.attachment_entries.push(att);
        self.remint_media_previews(host);
    }

    // 48. fetchAndHydrateUnbackedMedia
    pub fn fetch_and_hydrate_unbacked_media(&mut self, host: &mut dyn ComposerViewHost, att_id: &str, url: &str, name: &str, size: u64) -> bool {
        if !self.props.has_upload || url.is_empty() {
            let sid = self.props.draft_scope_key.clone().or_else(|| self.props.session_id.clone());
            self.patch_pill_entry(host, sid.as_deref(), att_id, None, None, false, Some("upload-interrupted".to_string()));
            return false;
        }
        let sid = self.props.draft_scope_key.clone().or_else(|| self.props.session_id.clone());
        self.drive_pill_upload(host, sid.as_deref(), att_id, name, size)
    }

    // 49. patchPillEntry
    pub fn patch_pill_entry(
        &mut self,
        host: &mut dyn ComposerViewHost,
        sid: Option<&str>,
        att_id: &str,
        file_id: Option<String>,
        media_type: Option<String>,
        uploading: bool,
        error: Option<String>,
    ) {
        if let Some(entry) = self.attachment_entries.iter_mut().find(|e| e.att_id == att_id) {
            if file_id.is_some() {
                entry.file_id = file_id.clone();
            }
            if media_type.is_some() {
                entry.media_type = media_type.clone();
            }
            entry.uploading = uploading;
            entry.error = error.clone();
            entry.upload_progress = None;
        }
        let scope = self.attachment_scope(sid);
        host.save_draft_attachments(&scope, &self.attachment_entries);
        if let Some(snap_entries) = self.history_entry_snapshot.as_mut() {
            if let Some(entry) = snap_entries.iter_mut().find(|e| e.att_id == att_id) {
                if file_id.is_some() {
                    entry.file_id = file_id;
                }
                if media_type.is_some() {
                    entry.media_type = media_type;
                }
                entry.uploading = uploading;
                entry.error = error;
            }
        }
    }

    // 50. focus
    pub fn focus(&self, host: &mut dyn ComposerViewHost) {
        host.editor_focus();
    }

    // 51. insertQuote
    pub fn insert_quote(&self, host: &mut dyn ComposerViewHost, quote: &str, comment: Option<&str>, source: Option<&str>) {
        host.editor_insert_quote(quote, comment, source);
    }

    // 52. loadAttachmentsForEdit
    pub fn load_attachments_for_edit(&mut self, host: &mut dyn ComposerViewHost, atts: &[ComposerViewAttachmentEntry]) {
        self.pending_seed_entries = Some(atts.to_vec());
        self.attachment_entries = atts.to_vec();
        self.attachment_inventory.ordered_ids = atts.iter().map(|a| a.att_id.clone()).collect();
        self.attachment_inventory.active_ids = atts.iter().map(|a| a.att_id.clone()).collect();
        self.remint_media_previews(host);
        self.pending_seed_entries = None;
    }

    // 53. loadForEdit
    pub fn load_for_edit(&mut self, host: &mut dyn ComposerViewHost, value: &str, snapshot: Option<ComposerViewSnapshot>) {
        match snapshot {
            None => {
                self.text = value.to_string();
                host.editor_set_text(value);
            }
            Some(snap) => {
                self.text = snap.text.clone();
                self.attachment_entries = snap.attachments.clone();
                host.editor_set_snapshot(&snap);
                self.remint_media_previews(host);
                host.editor_focus();
            }
        }
    }

    // 54. restoreDraftEntries
    pub fn restore_draft_entries(&mut self, host: &mut dyn ComposerViewHost, entries: &[ComposerViewAttachmentEntry]) {
        self.attachment_entries = entries.to_vec();
        host.editor_set_text(&self.text);
        self.remint_media_previews(host);
    }

    // 55. submitAssembly
    pub fn submit_assembly(&self) -> (Vec<ComposerViewAttachmentEntry>, Vec<String>, Vec<String>) {
        let mut prompt_atts = Vec::new();
        let mut file_ids = Vec::new();
        let mut media_ids = Vec::new();
        for id in &self.attachment_inventory.ordered_ids {
            if let Some(entry) = self.attachment_entries.iter().find(|e| &e.att_id == id) {
                if entry.kind == "image" || entry.kind == "video" {
                    media_ids.push(id.clone());
                } else {
                    file_ids.push(id.clone());
                }
                prompt_atts.push(entry.clone());
            }
        }
        (prompt_atts, file_ids, media_ids)
    }

    // 56. rewriteForSubmit
    pub fn rewrite_for_submit(&self, trimmed: &str) -> String {
        trimmed.to_string()
    }

    // 57. preserveAttachmentPills
    pub fn preserve_attachment_pills(&self) -> Vec<ComposerViewAttachmentEntry> {
        self.attachment_entries.clone()
    }

    // 58. persistPillsForDeparture
    pub fn persist_pills_for_departure(&mut self, host: &mut dyn ComposerViewHost, entries: &[ComposerViewAttachmentEntry]) {
        if entries.is_empty() {
            return;
        }
        let scope = self.attachment_scope(None);
        host.save_draft_attachments(&scope, entries);
    }

    // 59. submitCommandContext
    pub fn submit_command_context(&self) -> Value {
        serde_json::json!({
            "working": self.props.working,
            "running": self.props.running,
            "queueLength": self.props.queue_len,
            "goalMode": self.props.goal_mode,
            "towerEnabled": self.props.tower_experiment_enabled,
            "towerAvailable": self.props.tower_available,
            "towerActive": self.props.tower_mode,
            "planEnabled": self.props.plan_enabled,
            "swarmEnabled": self.props.swarm_enabled,
            "goalEnabled": self.props.goal_enabled,
        })
    }

    // 60. currentSubmitDecision
    pub fn current_submit_decision(&self) -> ComposerViewSubmitDecision {
        if self.props.submit_disabled {
            return ComposerViewSubmitDecision { kind: "noop".to_string(), ..Default::default() };
        }
        let trimmed = self.text.trim().to_string();
        let (atts, _, _) = self.submit_assembly();
        let blocked = self.attachment_entries.iter().any(|e| e.uploading || e.error.is_some());
        if (trimmed.is_empty() && atts.is_empty()) || blocked {
            return ComposerViewSubmitDecision { kind: "noop".to_string(), ..Default::default() };
        }
        let rewritten = self.rewrite_for_submit(&trimmed);
        if !self.props.is_side_chat && trimmed.starts_with('/') {
            let cmd = trimmed.split_whitespace().next().unwrap_or("").to_string();
            let mode = match cmd.as_str() {
                "/plan" => Some("plan"),
                "/goal" => Some("goal"),
                "/swarm" => Some("swarm"),
                "/tower" => Some("tower"),
                _ => None,
            };
            if let Some(m) = mode {
                if trimmed == cmd {
                    return ComposerViewSubmitDecision {
                        kind: "mode".to_string(),
                        cmd: Some(cmd),
                        mode: Some(m.to_string()),
                        history_text: trimmed.clone(),
                        restore_text: trimmed,
                        ..Default::default()
                    };
                }
            }
            return ComposerViewSubmitDecision {
                kind: "builtin-command".to_string(),
                cmd: Some(cmd),
                text: rewritten.clone(),
                edit_text: rewritten,
                restore_text: trimmed.clone(),
                history_text: trimmed,
                attachments: atts,
                ..Default::default()
            };
        }
        ComposerViewSubmitDecision {
            kind: "submit".to_string(),
            text: rewritten.clone(),
            edit_text: rewritten,
            restore_text: trimmed.clone(),
            history_text: trimmed,
            attachments: atts,
            ..Default::default()
        }
    }

    // 61. isBlockedByProjectTrust
    pub fn is_blocked_by_project_trust(&self, decision: &ComposerViewSubmitDecision) -> bool {
        if self.props.session_submit_blocked_reason.is_none() {
            return false;
        }
        matches!(decision.kind.as_str(), "submit" | "multi-skill-activation" | "prompt-command")
            || (decision.kind == "builtin-command"
                && matches!(decision.cmd.as_deref(), Some("/compact" | "/init" | "/undo")))
    }

    // 62. resetAfterDispatch
    pub fn reset_after_dispatch(&mut self, host: &mut dyn ComposerViewHost, clear_attachments: bool) {
        self.text.clear();
        host.editor_set_text("");
        host.clear_draft();
        if clear_attachments {
            self.clear_draft_attachments(host);
        }
        self.slash_open = false;
        self.mention_open = false;
        self.collapse_and_refit(0.0, COMPOSER_RESTING_HEIGHT_FALLBACK_PX);
    }

    // 63. clearAfterDispatch
    pub fn clear_after_dispatch(&mut self, host: &mut dyn ComposerViewHost, expected: Option<&ComposerViewSnapshot>) {
        if self.editor_session_scope != self.attachment_scope(None) {
            return;
        }
        if self.props.defer_submit_reset {
            let Some(exp) = expected else {
                return;
            };
            let current = host.editor_get_snapshot();
            if current.text != exp.text
                || current.attachment_order != exp.attachment_order
                || current.browser_references != exp.browser_references
            {
                return;
            }
        }
        self.reset_after_dispatch(host, true);
    }

    // 64. passSubmitGate
    pub fn pass_submit_gate(&mut self, host: &mut dyn ComposerViewHost) -> bool {
        if self.props.session_submit_blocked_reason.is_some() {
            return false;
        }
        if !host.before_submit() {
            return false;
        }
        if self.props.host_setup_id.is_some() {
            self.open_host_setup(host);
            return false;
        }
        true
    }

    // 65. handleSteer
    pub fn handle_steer(&mut self, host: &mut dyn ComposerViewHost) -> bool {
        let decision = self.current_submit_decision();
        if !matches!(decision.kind.as_str(), "submit" | "multi-skill-activation" | "prompt-command") {
            return false;
        }
        if !self.pass_submit_gate(host) {
            return false;
        }
        let snap = host.editor_get_snapshot();
        host.history_push(&decision.history_text, Some(&snap));
        self.history_entry_snapshot = None;
        if !self.props.defer_submit_reset || decision.kind == "prompt-command" {
            self.clear_after_dispatch(host, None);
        }
        host.emit_steer(serde_json::json!({
            "text": decision.text,
            "restoreText": decision.restore_text,
            "editText": decision.edit_text,
        }));
        true
    }

    // 66. handleQueue
    pub fn handle_queue(&mut self, host: &mut dyn ComposerViewHost) -> bool {
        let decision = self.current_submit_decision();
        if !matches!(decision.kind.as_str(), "submit" | "multi-skill-activation" | "prompt-command") {
            return false;
        }
        if !self.pass_submit_gate(host) {
            return false;
        }
        let snap = host.editor_get_snapshot();
        host.history_push(&decision.history_text, Some(&snap));
        self.history_entry_snapshot = None;
        if !self.props.defer_submit_reset || decision.kind == "prompt-command" {
            self.clear_after_dispatch(host, None);
        }
        host.emit_submit(serde_json::json!({
            "text": decision.text,
            "restoreText": decision.restore_text,
            "editText": decision.edit_text,
            "forceQueue": true,
        }));
        true
    }

    // 67. handleSubmit
    pub fn handle_submit(&mut self, host: &mut dyn ComposerViewHost) -> bool {
        if self.shell_command_text().is_some() {
            if self.props.submit_disabled || !self.pass_submit_gate(host) {
                return false;
            }
            return self.submit_shell_command(host);
        }
        let decision = self.current_submit_decision();
        if decision.kind == "noop" || self.is_blocked_by_project_trust(&decision) {
            return false;
        }
        if decision.kind == "disabled-command" {
            host.notify("warning", &host.translate("composer.disabledCommand"));
            return false;
        }
        if decision.kind == "invalid-command" {
            host.notify("warning", &host.translate("composer.noArgCommand"));
            return false;
        }
        if decision.kind == "submit" && !self.pass_submit_gate(host) {
            return false;
        }
        let snap = host.editor_get_snapshot();
        host.history_push(&decision.history_text, Some(&snap));
        self.history_entry_snapshot = None;
        match decision.kind.as_str() {
            "mode" => {
                let saved = self.preserve_attachment_pills();
                self.reset_after_dispatch(host, false);
                match decision.mode.as_deref() {
                    Some("plan") => self.arm_plan_mode(host),
                    Some("goal") => self.arm_goal_mode(host),
                    Some("swarm") => {
                        if !self.props.swarm_mode {
                            host.toggle_swarm_mode();
                        }
                    }
                    Some("tower") => {
                        if !self.props.tower_mode {
                            host.toggle_tower_mode();
                        }
                    }
                    _ => {}
                }
                self.attachment_entries = saved;
            }
            "plugin-command" => {
                self.reset_after_dispatch(host, true);
                if let Err(err) = host.activate_plugin_command(
                    decision.plugin_id.as_deref().unwrap_or(""),
                    decision.command_name.as_deref().unwrap_or(""),
                    decision.args.as_deref().unwrap_or(""),
                ) {
                    host.notify("error", &err);
                }
            }
            "builtin-command" => {
                let saved = self.preserve_attachment_pills();
                self.reset_after_dispatch(host, false);
                if decision.leave {
                    self.persist_pills_for_departure(host, &saved);
                } else {
                    self.attachment_entries = saved;
                }
                host.emit_command(serde_json::json!({
                    "cmd": decision.cmd,
                    "restoreText": decision.restore_text,
                }));
            }
            _ => {
                if !self.props.defer_submit_reset {
                    self.clear_after_dispatch(host, None);
                }
                if !self.props.is_side_chat && self.props.running {
                    if self.props.running_send_mode == "steer" {
                        host.emit_steer(serde_json::json!({ "text": decision.text }));
                    } else {
                        host.emit_submit(serde_json::json!({ "text": decision.text, "forceQueue": true }));
                    }
                } else {
                    host.emit_submit(serde_json::json!({ "text": decision.text }));
                }
            }
        }
        true
    }

    // 68. clearCompositionEndTimer
    pub fn clear_composition_end_timer(&mut self) {
        self.composition_end_timer_active = false;
    }

    // 69. handleCompositionStart
    pub fn handle_composition_start(&mut self) {
        self.clear_composition_end_timer();
        self.is_composing_text = true;
    }

    // 70. handleCompositionEnd
    pub fn handle_composition_end(&mut self) {
        self.clear_composition_end_timer();
        self.is_composing_text = false;
    }

    // 71. isComposingKeyEvent
    pub fn is_composing_key_event(&self, is_composing: bool, key_code: u32) -> bool {
        self.is_composing_text || is_composing || key_code == 229
    }

    // 72. acceptPromptPrediction
    pub fn accept_prompt_prediction(&mut self, host: &mut dyn ComposerViewHost, key: &str) -> bool {
        if !self.props.prompt_prediction_available {
            return false;
        }
        host.accept_prompt_prediction(key).is_some()
    }

    // 73. dismissMobilePrediction
    pub fn dismiss_mobile_prediction(&mut self) {
        if let Some(id) = self.props.prompt_prediction_id.clone() {
            self.mobile_prediction_dismissed_id = Some(id);
        }
    }

    // 74. applyMobilePrediction
    pub fn apply_mobile_prediction(&mut self, host: &mut dyn ComposerViewHost) {
        if !self.props.is_mobile {
            return;
        }
        if let Some(id) = self.props.prompt_prediction_id.clone() {
            self.mobile_prediction_dismissed_id = Some(id);
            let _ = self.accept_prompt_prediction(host, "tab");
        }
    }

    // 75. mediaPlaceholderIds
    pub fn media_placeholder_ids(value: &str) -> Vec<String> {
        let mut ids = Vec::new();
        let mut rest = value;
        while let Some(open) = rest.find('[') {
            rest = &rest[open + 1..];
            let Some(close) = rest.find(']') else {
                break;
            };
            let inside = &rest[..close];
            if inside.starts_with("image #") || inside.starts_with("video #") {
                let mut parts = inside.split_whitespace();
                if let (Some(kind), Some(num)) = (parts.next(), parts.next()) {
                    ids.push(format!("{kind} {num}"));
                }
            }
            rest = &rest[close + 1..];
        }
        ids
    }

    // 76. droppedMediaPlaceholders
    pub fn dropped_media_placeholders(original: &str, rewritten: &str) -> bool {
        let orig = Self::media_placeholder_ids(original);
        if orig.is_empty() {
            return false;
        }
        let kept: HashSet<String> = Self::media_placeholder_ids(rewritten).into_iter().collect();
        orig.iter().any(|id| !kept.contains(id))
    }

    // 77. runPromptOptimize
    pub fn run_prompt_optimize(&mut self, host: &mut dyn ComposerViewHost, original: &str, timeout_ms: Option<u64>) {
        self.prompt_optimize_request_seq += 1;
        let origin_scope = self.attachment_scope(None);
        self.prompt_optimize_state = Some(ComposerViewPromptOptimizeState {
            phase: "running".to_string(),
            original: original.to_string(),
            rewritten: String::new(),
            origin_scope: Some(origin_scope.clone()),
        });
        match host.optimize_prompt(original, timeout_ms) {
            Ok(res) => {
                let rewritten = res.trim().to_string();
                if rewritten.is_empty() {
                    self.prompt_optimize_state = None;
                    host.notify("error", &host.translate("commands.optimize.noSession"));
                    return;
                }
                if Self::dropped_media_placeholders(original, &rewritten) {
                    self.prompt_optimize_state = None;
                    host.notify("warning", &host.translate("commands.optimize.droppedMedia"));
                    return;
                }
                self.prompt_optimize_state = Some(ComposerViewPromptOptimizeState {
                    phase: "review".to_string(),
                    original: original.to_string(),
                    rewritten,
                    origin_scope: Some(origin_scope),
                });
            }
            Err(err) => {
                if err.to_lowercase().contains("timeout") {
                    self.prompt_optimize_state = Some(ComposerViewPromptOptimizeState {
                        phase: "timeout".to_string(),
                        original: original.to_string(),
                        rewritten: String::new(),
                        origin_scope: Some(origin_scope),
                    });
                } else {
                    self.prompt_optimize_state = None;
                    host.notify("error", &err);
                }
            }
        }
    }

    // 78. optimizeCurrentDraft
    pub fn optimize_current_draft(&mut self, host: &mut dyn ComposerViewHost, override_text: Option<&str>) {
        if self.props.is_side_chat
            || self.prompt_optimize_state.as_ref().map(|s| s.phase.as_str()) == Some("running")
        {
            return;
        }
        let raw = override_text.unwrap_or(&self.text).trim().to_string();
        if raw.is_empty() {
            host.notify("info", &host.translate("commands.optimize.empty"));
            return;
        }
        let timeout = self.props.prompt_optimizer_timeout_ms;
        self.run_prompt_optimize(host, &raw, timeout);
    }

    // 79. acceptPromptOptimize
    pub fn accept_prompt_optimize(&mut self, host: &mut dyn ComposerViewHost) {
        let Some(state) = self.prompt_optimize_state.take() else {
            return;
        };
        if state.phase != "review" {
            return;
        }
        if let Some(origin) = state.origin_scope {
            if origin != self.attachment_scope(None) {
                return;
            }
        }
        self.text = state.rewritten;
        host.editor_set_text(&self.text);
        self.handle_input(host);
        host.notify("success", &host.translate("commands.optimize.done"));
    }

    // 80. discardPromptOptimize
    pub fn discard_prompt_optimize(&mut self) {
        self.prompt_optimize_request_seq += 1;
        self.prompt_optimize_state = None;
    }

    // 81. cancelPromptOptimize
    pub fn cancel_prompt_optimize(&mut self, host: &mut dyn ComposerViewHost) {
        self.prompt_optimize_request_seq += 1;
        self.prompt_optimize_state = None;
        host.notify("info", &host.translate("commands.optimize.cancelled"));
    }

    // 82. retryPromptOptimize
    pub fn retry_prompt_optimize(&mut self, host: &mut dyn ComposerViewHost) {
        let Some(state) = self.prompt_optimize_state.clone() else {
            return;
        };
        if state.phase != "timeout" {
            return;
        }
        self.run_prompt_optimize(host, &state.original, Some(COMPOSER_PROMPT_OPTIMIZER_RETRY_TIMEOUT_MS));
    }

    // 83. submitShellCommand
    pub fn submit_shell_command(&mut self, host: &mut dyn ComposerViewHost) -> bool {
        if self.shell_run.as_ref().map(|r| r.status.as_str()) == Some("running") {
            return false;
        }
        if self.props.submit_disabled || self.props.session_submit_blocked_reason.is_some() {
            return false;
        }
        let command = self.shell_command_text().unwrap_or("").trim().to_string();
        if command.is_empty() {
            host.notify("info", &host.translate("composer.shellEmpty"));
            return false;
        }
        if !self.attachment_entries.is_empty() {
            host.notify("warning", &host.translate("composer.shellNoAttachments"));
            return false;
        }
        if self.props.running {
            host.notify("warning", &host.translate("composer.shellBusy"));
            return false;
        }
        let cmd_id = self.next_id("sh");
        self.shell_run = Some(ComposerViewShellRunState {
            command_id: cmd_id.clone(),
            command: command.clone(),
            status: "running".to_string(),
            ..Default::default()
        });
        self.text.clear();
        host.editor_set_text("");
        match host.run_shell_command(&command, &cmd_id) {
            Ok((stdout, stderr, is_error, backgrounded)) => {
                self.shell_run = Some(ComposerViewShellRunState {
                    command_id: cmd_id,
                    command,
                    status: "done".to_string(),
                    stdout,
                    stderr,
                    is_error,
                    backgrounded,
                    error: None,
                });
                true
            }
            Err(err) => {
                self.shell_run = Some(ComposerViewShellRunState {
                    command_id: cmd_id,
                    command,
                    status: "error".to_string(),
                    error: Some(err),
                    ..Default::default()
                });
                false
            }
        }
    }

    // 84. cancelShellCommand
    pub fn cancel_shell_command(&mut self, host: &mut dyn ComposerViewHost) {
        let Some(run) = self.shell_run.take() else {
            return;
        };
        if run.status != "running" {
            return;
        }
        host.cancel_shell_command(&run.command_id);
        host.notify("info", &host.translate("composer.shellCancelled"));
    }

    // 85. handleKeydown
    pub fn handle_keydown(&mut self, host: &mut dyn ComposerViewHost, key: &str, ctrl: bool, meta: bool, shift: bool, alt: bool, is_composing: bool) -> bool {
        if self.is_composing_key_event(is_composing, 0) {
            return false;
        }
        if self.work_mode().is_some() && key == "Backspace" && !shift && !alt && !meta && !ctrl && self.caret_start == 0 && self.caret_end == 0 {
            self.clear_work_mode(host);
            return true;
        }
        if key == "Escape" {
            if self.add_menu_open {
                self.close_add_menu();
                return true;
            }
            if self.dropdown_open {
                self.close_dropdown();
                return true;
            }
            if self.perm_dropdown_open {
                self.close_perm_dropdown();
                return true;
            }
            if self.ctx_card_open {
                self.close_ctx_card();
                return true;
            }
            if self.slash_open {
                self.slash_open = false;
                return true;
            }
            if self.mention_open {
                self.mention_open = false;
                return true;
            }
        }
        if self.slash_open && self.slash_items_count > 0 {
            if key == "ArrowDown" {
                self.slash_active = (self.slash_active + 1) % self.slash_items_count;
                return true;
            }
            if key == "ArrowUp" {
                self.slash_active = (self.slash_active + self.slash_items_count - 1) % self.slash_items_count;
                return true;
            }
        }
        if self.mention_open && self.mention_items_count > 0 {
            if key == "ArrowDown" {
                self.mention_active = (self.mention_active + 1) % self.mention_items_count;
                return true;
            }
            if key == "ArrowUp" {
                self.mention_active = (self.mention_active + self.mention_items_count - 1) % self.mention_items_count;
                return true;
            }
        }
        if (key == "Tab" || key == "ArrowRight") && !shift && !alt && !meta && !ctrl {
            if self.accept_prompt_prediction(host, if key == "Tab" { "tab" } else { "right" }) {
                return true;
            }
        }
        if key.eq_ignore_ascii_case("s") && (ctrl || meta) && !shift && !alt {
            if !self.props.is_side_chat && self.props.running {
                if self.props.queue_len > 0 {
                    host.emit_steer_queued(0);
                } else {
                    let _ = self.handle_steer(host);
                }
            }
            return true;
        }
        if key.eq_ignore_ascii_case("g") && ctrl && !shift && !alt && !meta {
            self.optimize_current_draft(host, None);
            return true;
        }
        if key == "Enter" && (meta || ctrl) && !shift && !alt && self.props.running && !self.props.is_side_chat {
            if self.props.running_send_mode == "steer" {
                let _ = self.handle_queue(host);
            } else {
                let _ = self.handle_steer(host);
            }
            return true;
        }
        if !self.expanded && !self.slash_open && !self.mention_open && !shift && !alt && !meta && !ctrl {
            if key == "ArrowUp" && host.history_can_recall_older() {
                host.history_recall_older();
                return true;
            }
            if key == "ArrowDown" && host.history_is_browsing() {
                host.history_recall_newer();
                return true;
            }
        }
        if key == "Enter" && shift {
            self.insert_newline_at_caret(host);
            return true;
        }
        if key == "Enter" && !self.expanded {
            let _ = self.handle_submit(host);
            return true;
        }
        false
    }

    // 86. insertNewlineAtCaret
    pub fn insert_newline_at_caret(&mut self, host: &mut dyn ComposerViewHost) {
        self.text.push('\n');
        host.editor_insert_newline();
    }

    // 87. menuElement
    pub fn menu_element(id: &str) -> String {
        id.to_string()
    }

    // 88. updateAddScrollState
    pub fn update_add_scroll_state(&mut self, scroll_top: f64, scroll_height: f64, client_height: f64, inset: f64, min_thumb: f64) {
        if scroll_height <= client_height + 1.0 {
            self.add_thumb = None;
            return;
        }
        let track = (client_height - inset * 2.0).max(1.0);
        let height = ((client_height / scroll_height) * track).max(min_thumb);
        let max_scroll = (scroll_height - client_height).max(1.0);
        let top = inset + (scroll_top / max_scroll) * (track - height);
        self.add_thumb = Some(ComposerViewScrollThumb { top, height });
    }

    // 89. onAddMenuScroll
    pub fn on_add_menu_scroll(&mut self, scroll_top: f64, scroll_height: f64, client_height: f64) {
        self.update_add_scroll_state(scroll_top, scroll_height, client_height, 4.0, 24.0);
    }

    // 90. closeOverlays
    pub fn close_overlays(&mut self) {
        self.slash_open = false;
        self.mention_open = false;
        self.close_add_menu();
        self.close_dropdown();
        self.close_perm_dropdown();
        self.close_ctx_card();
        self.close_media_attachment();
    }

    // 91. isEmpty
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachment_entries.is_empty()
    }

    // 92. toggleDropdown
    pub fn toggle_dropdown(&mut self, host: &mut dyn ComposerViewHost, target_sid: Option<&str>) {
        let opening = !self.dropdown_open;
        if opening {
            host.refresh_all_providers();
            self.prepare_model_menu(target_sid);
            self.perm_dropdown_open = false;
            self.add_menu_open = false;
            self.close_ctx_card();
            self.viewport_listeners_attached = true;
        }
        self.dropdown_open = opening;
        self.sync_doc_click_listener();
        if !self.any_menu_open() {
            self.remove_model_menu_viewport_listeners();
        }
    }

    // 93. closeDropdown
    pub fn close_dropdown(&mut self) {
        self.dropdown_open = false;
        self.sync_doc_click_listener();
        if !self.any_menu_open() {
            self.remove_model_menu_viewport_listeners();
        }
    }

    // 94. togglePermDropdown
    pub fn toggle_perm_dropdown(&mut self) {
        self.perm_dropdown_open = !self.perm_dropdown_open;
        if self.perm_dropdown_open {
            self.dropdown_open = false;
            self.add_menu_open = false;
            self.close_ctx_card();
            self.add_model_menu_viewport_listeners();
        }
        self.sync_doc_click_listener();
    }

    // 95. closePermDropdown
    pub fn close_perm_dropdown(&mut self) {
        self.perm_dropdown_open = false;
        self.sync_doc_click_listener();
        if !self.any_menu_open() {
            self.remove_model_menu_viewport_listeners();
        }
    }

    // 96. toggleAddMenu
    pub fn toggle_add_menu(&mut self) {
        self.add_menu_open = !self.add_menu_open;
        if self.add_menu_open {
            self.dropdown_open = false;
            self.perm_dropdown_open = false;
            self.close_ctx_card();
            self.slash_open = false;
            self.mention_open = false;
        }
        self.sync_doc_click_listener();
    }

    // 97. closeAddMenu
    pub fn close_add_menu(&mut self) {
        self.add_menu_open = false;
        self.sync_doc_click_listener();
    }

    // 98. clearCtxHoverCloseTimer
    pub fn clear_ctx_hover_close_timer(&mut self) {
        self.ctx_hover_close_timer_active = false;
    }

    // 99. openCtxCard
    pub fn open_ctx_card(&mut self, pinned: bool) {
        self.clear_ctx_hover_close_timer();
        self.ctx_card_pinned = pinned;
        if !self.ctx_card_open {
            self.ctx_card_open = true;
            self.close_dropdown();
            self.close_perm_dropdown();
            self.add_menu_open = false;
            self.slash_open = false;
            self.mention_open = false;
            self.add_model_menu_viewport_listeners();
        }
        self.sync_doc_click_listener();
    }

    // 100. toggleCtxCard
    pub fn toggle_ctx_card(&mut self) {
        if self.ctx_card_open && self.ctx_card_pinned {
            self.close_ctx_card();
        } else {
            self.open_ctx_card(true);
        }
    }

    // 101. closeCtxCard
    pub fn close_ctx_card(&mut self) {
        self.clear_ctx_hover_close_timer();
        self.ctx_card_pinned = false;
        self.ctx_card_open = false;
        self.sync_doc_click_listener();
        if !self.any_menu_open() {
            self.remove_model_menu_viewport_listeners();
        }
    }

    // 102. onCtxTriggerPointerEnter
    pub fn on_ctx_trigger_pointer_enter(&mut self, pointer_type: &str) {
        if pointer_type != "mouse" {
            return;
        }
        self.clear_ctx_hover_close_timer();
        if self.dropdown_open || self.perm_dropdown_open || self.add_menu_open {
            return;
        }
        if !self.ctx_card_open {
            self.open_ctx_card(false);
        }
    }

    // 103. onCtxCardPointerEnter
    pub fn on_ctx_card_pointer_enter(&mut self, pointer_type: &str) {
        if pointer_type == "mouse" {
            self.clear_ctx_hover_close_timer();
        }
    }

    // 104. onCtxSurfacePointerLeave
    pub fn on_ctx_surface_pointer_leave(&mut self, pointer_type: &str) {
        if pointer_type != "mouse" || !self.ctx_card_open || self.ctx_card_pinned {
            return;
        }
        self.ctx_hover_close_timer_active = true;
    }

    // 105. selectAddItem
    pub fn select_add_item(&mut self, host: &mut dyn ComposerViewHost, id: &str) {
        match id {
            "files" => self.on_add_files(host),
            "screenshot" => self.on_add_screenshot(host),
            "slash" => self.on_add_slash_menu(host),
            "mention" => self.on_add_mention_menu(host),
            "goal" => self.on_add_goal_mode(host),
            "plan" => self.on_add_plan_mode(host),
            "swarm" => self.on_add_swarm_mode(host),
            "tower" => self.on_add_tower_mode(host),
            _ => {}
        }
        if !(self.props.is_mobile && id == "files") {
            self.focus(host);
        }
    }

    // 106. onAddMenuKeydown
    pub fn on_add_menu_keydown(&mut self, host: &mut dyn ComposerViewHost, key: &str, active_index: usize, count: usize) -> Option<usize> {
        if key == "Escape" {
            self.close_add_menu();
            self.focus(host);
            return None;
        }
        if key == "Tab" {
            self.close_add_menu();
            return None;
        }
        if count == 0 {
            return None;
        }
        if key == "ArrowDown" {
            return Some((active_index + 1) % count);
        }
        if key == "ArrowUp" {
            return Some((active_index + count - 1) % count);
        }
        None
    }

    // 107. onAddFiles
    pub fn on_add_files(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        host.open_file_picker();
    }

    // 108. onAddScreenshot
    pub fn on_add_screenshot(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        host.capture_screenshot();
    }

    // 109. onConfigureScreenshotShortcut
    pub fn on_configure_screenshot_shortcut(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        host.configure_screenshot_shortcut();
    }

    // 110. primeComposerToken
    pub fn prime_composer_token(&mut self, host: &mut dyn ComposerViewHost, token: char) {
        self.close_add_menu();
        let start = self.caret_start.min(self.text.len());
        let end = self.caret_end.min(self.text.len()).max(start);
        let needs_space = start > 0
            && self
                .text
                .as_bytes()
                .get(start - 1)
                .map(|b| !b.is_ascii_whitespace())
                .unwrap_or(false);
        let value = if needs_space {
            format!(" {token}")
        } else {
            token.to_string()
        };
        host.editor_replace_range(start, end, &value);
        self.text.replace_range(start..end, &value);
        if token == '/' {
            self.slash_open = true;
        } else {
            self.mention_open = true;
        }
    }

    // 111. onAddSlashMenu
    pub fn on_add_slash_menu(&mut self, host: &mut dyn ComposerViewHost) {
        self.prime_composer_token(host, '/');
    }

    // 112. onAddMentionMenu
    pub fn on_add_mention_menu(&mut self, host: &mut dyn ComposerViewHost) {
        self.prime_composer_token(host, '@');
    }

    // 113. onAddGoalMode
    pub fn on_add_goal_mode(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        if !self.props.goal_mode {
            self.arm_goal_mode(host);
        }
    }

    // 114. onAddPlanMode
    pub fn on_add_plan_mode(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        if !self.plan_on() {
            self.arm_plan_mode(host);
        }
    }

    // 115. onAddSwarmMode
    pub fn on_add_swarm_mode(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        if !self.props.swarm_mode {
            host.toggle_swarm_mode();
            self.props.swarm_mode = true;
        }
    }

    // 116. onAddTowerMode
    pub fn on_add_tower_mode(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_add_menu();
        if !self.props.tower_mode {
            host.toggle_tower_mode();
            self.props.tower_mode = true;
        }
    }

    // 117. onDocClick
    pub fn on_doc_click(&mut self, inside_toolbar_or_add_menu: bool) {
        if !inside_toolbar_or_add_menu {
            self.close_dropdown();
            self.close_perm_dropdown();
            self.close_ctx_card();
            self.close_add_menu();
        }
    }

    // 118. refreshCtxSnapshot
    pub fn refresh_ctx_snapshot(&mut self, host: &mut dyn ComposerViewHost) {
        let Some(sid) = self.props.session_id.clone() else {
            self.ctx_loading = false;
            return;
        };
        if !self.ctx_card_open {
            self.ctx_loading = false;
            return;
        }
        self.ctx_fetch_token += 1;
        self.ctx_loading = true;
        self.ctx_error.clear();
        match host.fetch_context_summary(&sid) {
            Ok(val) => self.ctx_snapshot = Some(val),
            Err(err) => self.ctx_error = err,
        }
        self.ctx_loading = false;
    }

    // 119. handleCompactFromCard
    pub fn handle_compact_from_card(&mut self, host: &mut dyn ComposerViewHost) {
        self.close_ctx_card();
        host.emit_command(serde_json::json!({
            "cmd": "/compact",
            "preserveDraft": true,
        }));
    }

    // 120. onCtxCardKeydown
    pub fn on_ctx_card_keydown(&mut self, key: &str) -> bool {
        if key == "Escape" && self.ctx_card_open {
            self.close_ctx_card();
            return true;
        }
        false
    }

    // 121. formatThinkingSuffix
    pub fn format_thinking_suffix(&self, host: &dyn ComposerViewHost, model: Option<&ComposerViewModel>, level: &str) -> String {
        if level.is_empty() || level == "off" {
            return String::new();
        }
        let has_efforts = model.map(|m| !m.support_efforts.is_empty()).unwrap_or(false);
        if has_efforts && level != "on" {
            format!(" ({level})")
        } else {
            host.translate("composer.thinkingSuffix")
        }
    }

    // 122. prepareModelMenu
    pub fn prepare_model_menu(&mut self, target_sid: Option<&str>) {
        self.menu_opened_session_id = self.props.session_id.clone();
        self.menu_target_session_id = target_sid.map(str::to_string).or_else(|| self.props.session_id.clone());
        self.menu_opened_in_sheet = self.props.is_mobile;
        self.discard_menu_draft_on_close = false;
        let anchor_id = self.props.current_model_id.clone();
        self.menu_draft_model_id = anchor_id.clone();
        self.menu_draft_effort_segment = None;
        self.menu_selection_picked = false;
        self.menu_provider = anchor_id
            .as_deref()
            .and_then(|id| self.props.models.iter().find(|m| m.id == id))
            .map(|m| m.provider.clone())
            .or_else(|| self.props.models.first().map(|m| m.provider.clone()))
            .unwrap_or_default();
        self.sync_model_menu_snapshots(anchor_id.as_deref());
    }

    // 123. setQuickMenuDefaultModel
    pub fn set_quick_menu_default_model(&self, host: &mut dyn ComposerViewHost, model_id: &str) {
        if host.update_default_model(model_id) {
            host.notify("info", &host.translate("status.defaultModelSet"));
        }
    }

    // 124. onModelSelectAction
    pub fn on_model_select_action(&mut self, host: &mut dyn ComposerViewHost, action_type: &str, model_id: Option<&str>, provider_id: Option<&str>, effort: Option<&str>, from_search: bool) {
        match action_type {
            "set-default-model" => {
                if let Some(id) = model_id {
                    self.set_quick_menu_default_model(host, id);
                }
            }
            "select-provider" => {
                if let Some(pid) = provider_id {
                    if self.props.models.iter().any(|m| m.provider == pid) {
                        self.menu_provider = pid.to_string();
                        self.provider_models_snapshot = self
                            .props
                            .models
                            .iter()
                            .filter(|m| m.provider == pid)
                            .cloned()
                            .collect();
                    }
                }
            }
            "select-effort" => {
                if let Some(eff) = effort {
                    self.menu_draft_effort_segment = Some(eff.to_string());
                    self.menu_selection_picked = true;
                }
            }
            "select-model" => {
                let Some(id) = model_id else {
                    return;
                };
                let Some(selected) = self.props.models.iter().find(|m| m.id == id).cloned() else {
                    return;
                };
                self.menu_selection_picked = true;
                if self.menu_draft_model_id.as_deref() != Some(id) {
                    self.menu_draft_effort_segment = None;
                }
                self.menu_draft_model_id = Some(id.to_string());
                if let Some(eff) = effort {
                    self.menu_draft_effort_segment = if selected.support_efforts.iter().any(|e| e == eff) {
                        Some(eff.to_string())
                    } else {
                        None
                    };
                }
                if from_search {
                    self.menu_provider = selected.provider.clone();
                    self.provider_models_snapshot = self
                        .props
                        .models
                        .iter()
                        .filter(|m| m.provider == selected.provider)
                        .cloned()
                        .collect();
                }
            }
            _ => {}
        }
    }

    // 125. commitModelMenuDraft
    pub fn commit_model_menu_draft(&mut self, host: &mut dyn ComposerViewHost) {
        if self.discard_menu_draft_on_close {
            self.discard_menu_draft_on_close = false;
            return;
        }
        let Some(model_id) = self.menu_draft_model_id.clone() else {
            return;
        };
        if self.props.session_id != self.menu_opened_session_id {
            return;
        }
        if let Some(target_sid) = self.menu_target_session_id.as_deref() {
            if self.props.session_id.as_deref() != Some(target_sid) {
                let level = self.menu_draft_effort_segment.as_deref().unwrap_or("off");
                host.set_session_model(target_sid, &model_id, level);
                return;
            }
        }
        if self.menu_selection_picked {
            host.select_model(&model_id);
            host.save_model_selection(&model_id);
            if let Some(eff) = self.menu_draft_effort_segment.as_deref() {
                host.set_thinking(eff);
            }
        }
    }

    // 126. dismissModelMenu
    pub fn dismiss_model_menu(&mut self) {
        self.discard_menu_draft_on_close = true;
        self.close_dropdown();
    }

    // 127. clearWorkMode
    pub fn clear_work_mode(&mut self, host: &mut dyn ComposerViewHost) {
        match self.work_mode() {
            Some("goal") => {
                host.toggle_goal_mode();
                self.props.goal_mode = false;
            }
            Some("plan") => {
                host.toggle_plan_mode();
                self.props.plan_armed = false;
            }
            _ => {}
        }
    }

    // 128. menuDescStyle
    pub fn menu_desc_style(width: &str) -> HashMap<String, String> {
        let mut style = HashMap::new();
        if !width.is_empty() {
            style.insert("--composer-menu-desc-width".to_string(), width.to_string());
        }
        style
    }

    // 129. updatePermissionMenuPosition
    pub fn update_permission_menu_position(&mut self, anchor_left: f64, toolbar_left: f64) {
        self.permission_menu_left = format!("{}px", (anchor_left - toolbar_left).max(0.0).round() as i64);
    }

    // 130. updateModelMenuPosition
    pub fn update_model_menu_position(&mut self, anchor_right: f64, toolbar_right: f64, anchor_top: f64, viewport_top: f64) {
        self.model_menu_right = format!("{}px", (toolbar_right - anchor_right).max(0.0).round() as i64);
        self.web_model_menu_max_height = (anchor_top - viewport_top - 16.0).clamp(160.0, 480.0);
    }

    // 131. cssPx
    pub fn css_px(value: &str) -> f64 {
        let trimmed = value.trim().trim_end_matches("px");
        trimmed.parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(0.0)
    }

    // 132. canvasFont
    pub fn canvas_font(style: &str, weight: &str, size: &str, family: &str) -> String {
        let s = if style.is_empty() { "normal" } else { style };
        let w = if weight.is_empty() { "400" } else { weight };
        format!("{s} {w} {size} {family}")
    }

    // 133. letterSpacingPx
    pub fn letter_spacing_px(value: &str) -> f64 {
        if value == "normal" {
            0.0
        } else {
            Self::css_px(value)
        }
    }

    // 134. measureTextWidth
    pub fn measure_text_width(&self, host: &dyn ComposerViewHost, text: &str, font_size: f64) -> f64 {
        if text.is_empty() {
            0.0
        } else {
            host.measure_text_width(text, font_size)
        }
    }

    // 135. measureMenuDescriptions
    pub fn measure_menu_descriptions(&mut self, host: &dyn ComposerViewHost, descriptions: &[&str], font_size: f64) {
        let max_w = descriptions
            .iter()
            .map(|d| self.measure_text_width(host, d, font_size))
            .fold(0.0_f64, f64::max);
        self.permission_description_width = if max_w > 0.0 {
            format!("{}px", max_w.ceil() as i64)
        } else {
            String::new()
        };
    }

    // 136. scheduleMenuDescriptionMeasure
    pub fn schedule_menu_description_measure(&mut self) {
        self.menu_measure_scheduled = true;
    }

    // 137. choosePermission
    pub fn choose_permission(&mut self, host: &mut dyn ComposerViewHost, mode: &str) {
        host.set_permission(mode);
        self.props.permission = mode.to_string();
        self.close_perm_dropdown();
    }

    // 138. toolbarCollapseTokens
    pub fn toolbar_collapse_tokens(valve_floor: f64, expand_margin: f64) -> (f64, f64) {
        (
            if valve_floor.is_finite() && valve_floor > 0.0 { valve_floor } else { 56.0 },
            if expand_margin.is_finite() && expand_margin > 0.0 { expand_margin } else { 48.0 },
        )
    }

    // 139. rightClusterOverflows
    pub fn right_cluster_overflows(box_left: f64, item_rects: &[(f64, f64)]) -> bool {
        item_rects.iter().any(|(left, width)| *width > 0.0 && *left < box_left - 1.0)
    }

    // 140. lengthToken
    pub fn length_token(raw: &str, font_size: f64, fallback: f64) -> f64 {
        let trimmed = raw.trim();
        let num_part = trimmed.trim_end_matches("em").trim_end_matches("px");
        let Ok(value) = num_part.parse::<f64>() else {
            return fallback;
        };
        if !value.is_finite() {
            return fallback;
        }
        if trimmed.ends_with("em") {
            value * font_size
        } else {
            value
        }
    }

    // 141. textCrushed
    pub fn text_crushed(scroll_width: f64, client_width: f64, text_len: usize) -> bool {
        scroll_width > client_width + 1.0 || (client_width <= 0.0 && text_len > 0)
    }

    // 142. measureToolbarCollapse
    pub fn measure_toolbar_collapse(&mut self, toolbar_width: f64, name_width: f64, name_crushed: bool, right_overflows: bool) {
        let (valve_floor, expand_margin) = Self::toolbar_collapse_tokens(56.0, 48.0);
        if self.model_pill_gone {
            if toolbar_width > self.model_gone_at + expand_margin {
                self.model_pill_gone = false;
            }
            return;
        }
        if self.model_pill_collapsed {
            if toolbar_width > self.model_collapsed_at + expand_margin {
                self.model_pill_collapsed = false;
                return;
            }
            if right_overflows {
                self.model_gone_at = toolbar_width;
                self.model_pill_gone = true;
                if self.dropdown_open {
                    self.close_dropdown();
                }
            }
            return;
        }
        if self.toolbar_labels_collapsed && toolbar_width > self.labels_collapsed_at + expand_margin {
            self.toolbar_labels_collapsed = false;
            return;
        }
        if name_crushed && name_width < valve_floor {
            if !self.toolbar_labels_collapsed {
                self.labels_collapsed_at = toolbar_width;
                self.toolbar_labels_collapsed = true;
            } else {
                self.model_collapsed_at = toolbar_width;
                self.model_pill_collapsed = true;
            }
        }
    }

    // 143. openHostSetup
    pub fn open_host_setup(&self, host: &mut dyn ComposerViewHost) {
        if let Some(host_id) = self.props.host_setup_id.as_deref() {
            host.open_host_settings(host_id);
        }
    }

    // 144. syncModelMenuSnapshots
    pub fn sync_model_menu_snapshots(&mut self, anchor_model_id: Option<&str>) {
        let mut recent = Vec::new();
        for id in &self.props.recent_model_ids {
            if let Some(m) = self.props.models.iter().find(|m| &m.id == id) {
                recent.push(m.clone());
            }
        }
        if recent.is_empty() {
            if let Some(id) = anchor_model_id {
                if let Some(m) = self.props.models.iter().find(|m| m.id == id) {
                    recent.push(m.clone());
                }
            }
        }
        self.recent_models_snapshot = recent;
        self.provider_models_snapshot = if self.menu_provider.is_empty() {
            Vec::new()
        } else {
            self.props
                .models
                .iter()
                .filter(|m| m.provider == self.menu_provider)
                .cloned()
                .collect()
        };
    }

    // 145. clampToolbarPopupToViewport
    pub fn clamp_toolbar_popup_to_viewport(
        toolbar_top: f64,
        toolbar_bottom: f64,
        toolbar_left: f64,
        toolbar_right: f64,
        anchor_left: f64,
        anchor_right: f64,
        anchor_width: f64,
        menu_width: f64,
        menu_height: f64,
        viewport: (f64, f64, f64, f64),
        align: &str,
    ) -> (String, String, String, bool) {
        let (vp_left, vp_top, vp_w, vp_h) = viewport;
        let vp_right = vp_left + vp_w;
        let vp_bottom = vp_top + vp_h;
        let gap = 4.0;
        let margin = 8.0;
        let min_left = toolbar_right.min(toolbar_left.max(vp_left + margin));
        let max_right = min_left.max(toolbar_right.min(vp_right - margin));
        let avail_w = (max_right - min_left).max(0.0).floor();
        let mw = menu_width.min(avail_w);
        let offset = if align == "right" {
            let right_edge = anchor_right.max(min_left + mw).min(max_right);
            format!("{}px", (toolbar_right - right_edge).round() as i64)
        } else if align == "center" {
            let centered = anchor_left + anchor_width / 2.0 - mw / 2.0;
            let left_edge = centered.min(max_right - mw).max(min_left);
            format!("{}px", (left_edge - toolbar_left).round() as i64)
        } else {
            let left_edge = anchor_left.min(max_right - mw).max(min_left);
            format!("{}px", (left_edge - toolbar_left).round() as i64)
        };
        let above = toolbar_top - vp_top - gap - margin;
        let below = vp_bottom - toolbar_bottom - gap - margin;
        let (drop_down, max_h) = if menu_height > above && below > above {
            (true, below.max(0.0).floor())
        } else {
            (false, above.max(0.0).floor())
        };
        (offset, format!("{}px", avail_w as i64), format!("{}px", max_h as i64), drop_down)
    }

    // 146. clampModelMenuToViewport
    pub fn clamp_model_menu_to_viewport(&mut self, anchor_right: f64, toolbar_right: f64, anchor_top: f64, viewport_top: f64) {
        self.update_model_menu_position(anchor_right, toolbar_right, anchor_top, viewport_top);
    }

    // 147. clampPermissionMenuToViewport
    pub fn clamp_permission_menu_to_viewport(&mut self, host: &dyn ComposerViewHost, toolbar_rect: (f64, f64, f64, f64), anchor_rect: (f64, f64, f64), menu_size: (f64, f64)) {
        let (offset, max_w, max_h, drop_down) = Self::clamp_toolbar_popup_to_viewport(
            toolbar_rect.1,
            toolbar_rect.1 + toolbar_rect.3,
            toolbar_rect.0,
            toolbar_rect.0 + toolbar_rect.2,
            anchor_rect.0,
            anchor_rect.0 + anchor_rect.2,
            anchor_rect.2,
            menu_size.0,
            menu_size.1,
            host.viewport_bounds(),
            "left",
        );
        self.permission_menu_left = offset;
        self.permission_menu_max_width = max_w;
        self.permission_menu_max_height = max_h;
        self.perm_menu_drop_down = drop_down;
    }

    // 148. clampCtxCardToViewport
    pub fn clamp_ctx_card_to_viewport(&mut self, host: &dyn ComposerViewHost, toolbar_rect: (f64, f64, f64, f64), anchor_rect: (f64, f64, f64), menu_size: (f64, f64)) {
        let (offset, max_w, max_h, drop_down) = Self::clamp_toolbar_popup_to_viewport(
            toolbar_rect.1,
            toolbar_rect.1 + toolbar_rect.3,
            toolbar_rect.0,
            toolbar_rect.0 + toolbar_rect.2,
            anchor_rect.0,
            anchor_rect.0 + anchor_rect.2,
            anchor_rect.2,
            menu_size.0,
            menu_size.1,
            host.viewport_bounds(),
            "center",
        );
        self.ctx_card_left = offset;
        self.ctx_card_max_width = max_w;
        self.ctx_card_max_height = max_h;
        self.ctx_card_drop_down = drop_down;
    }

    // 149. onViewportResize
    pub fn on_viewport_resize(&mut self) {
        if !self.props.is_mobile {
            self.close_dropdown();
        }
        self.close_perm_dropdown();
        self.close_ctx_card();
    }

    // 150. addModelMenuViewportListeners
    pub fn add_model_menu_viewport_listeners(&mut self) {
        self.viewport_listeners_attached = true;
    }

    // 151. removeModelMenuViewportListeners
    pub fn remove_model_menu_viewport_listeners(&mut self) {
        self.viewport_listeners_attached = false;
    }
}

#[cfg(test)]
mod composer_production_mount_tests {
    #[core::prelude::v1::test]
    fn composer_mounts_one_bound_input_and_keeps_permission_confirmations() {
        let source = include_str!("Composer.rs");
        let card = source.split("pub fn composer_card(").nth(1).unwrap()
            .split("pub fn composer_link_title_resolver(").next().unwrap();
        assert_eq!(card.matches("Textarea::new(&self.input)").count(), 1);
        assert!(!card.contains(".textarea_el()"));
        assert!(!card.contains("start_permission_dialog_el("));
        assert!(card.contains("if self.show_perm_menu {"));
        assert!(card.contains("StartPermissionDialog::permission_options(true, self.locale())"));
        assert!(card.contains(".child(mode_confirm_el.unwrap_or_else("));
        assert!(card.contains(".child(trust_el.unwrap_or_else("));
    }

    #[core::prelude::v1::test]
    fn composer_workspace_trust_mounts_errors_retry_and_captured_target_guards() {
        let source = include_str!("Composer.rs");
        let card = source.split("let trust_el: Option<AnyElement>").nth(1).unwrap()
            .split("let delete_confirm_el:").next().unwrap();
        assert!(card.contains("self.workspace_trust.errors.get(&trust_key)"));
        assert!(card.contains("trust_error.as_deref()"));
        assert!(card.contains("self.workspace_trust.pending.contains_key(&trust_key)"));
        assert!(card.contains("workspace-trust-retry"));
        assert!(card.contains("this.fetch_active_trust(cx)"));
        assert!(card.contains("Some(confirm_key.as_str())"));
        assert!(card.contains("Some(reject_key.as_str())"));
        let dialog = include_str!("../chat/WorkspaceTrustDialog.rs");
        assert!(dialog.contains("workspace-trust-error"));
        assert!(dialog.contains("workspace-trust-busy"));
        let reject = dialog.split("pub fn reject_active_trust(").nth(1).unwrap();
        assert!(!reject.contains("cmd_tx"));
        assert!(!reject.contains("request_workspace_trust("));
    }
}
