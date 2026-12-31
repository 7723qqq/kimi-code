//! Desktop methods ported from renderer/components/chat/ConversationPane.rs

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

    pub fn try_load_older(&mut self) {
        if self.loading_older
            || self.view_agent != "main"
            || self.view.get("hasMore").and_then(Value::as_bool) != Some(true)
        {
            return;
        }
        if !self.transcript.near_start() {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(ordinal) = self
            .view
            .get("turns")
            .and_then(Value::as_array)
            .and_then(|t| t.first())
            .and_then(|t| t.get("ordinal"))
            .and_then(Value::as_i64)
        else {
            return;
        };
        self.loading_older = true;
        let _ = self.cmd_tx.send(UiCmd::LoadOlder(id, ordinal));
    }
}

pub fn conversation_pane_el(content: AnyElement, th: Theme) -> Div {
    div().size_full().bg(th.bg).flex().flex_col().child(content)
}

impl Desktop {

    pub fn turn_history_fetch(&mut self, cx: &mut Context<Self>) {
        let n: i64 = self.turn_hist_in.read(cx).value().trim().parse().unwrap_or(0);
        self.turn_hist_number = n;
        if n <= 0 {
            self.status = "请输入回合序号".into();
            cx.notify();
            return;
        }
        if let Some(sid) = self.selected.clone() {
            let _ = self.cmd_tx.send(UiCmd::TurnFileChanges(sid, n));
        }
        cx.notify();
    }

    pub fn scroll_to_transcript_line(&mut self, line_ix: usize, cx: &mut Context<Self>) {
        if line_ix >= self.lines.len() { return; }
        self.at_bottom = false;
        self.transcript.list.pause_following_tail();
        self.transcript_pending_scroll = Some(line_ix);
        cx.notify();
    }

    pub fn find_matched_lines(&self) -> Vec<usize> {
        if self.find_query.is_empty() {
            return Vec::new();
        }
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.text.contains(&self.find_query))
            .map(|(ix, _)| ix)
            .collect()
    }

    pub fn find_advance(&mut self, forward: bool, cx: &mut Context<Self>) {
        let matches = self.find_matched_lines();
        if matches.is_empty() {
            return;
        }
        let next = match self.find_pos {
            None => {
                if forward {
                    0
                } else {
                    matches.len() - 1
                }
            }
            Some(pos) => {
                if forward {
                    (pos + 1) % matches.len()
                } else if pos == 0 {
                    matches.len() - 1
                } else {
                    pos - 1
                }
            }
        };
        self.find_pos = Some(next);
        self.scroll_to_transcript_line(matches[next], cx);
        cx.notify();
    }

    pub fn search_items(&self) -> Vec<SearchItem> {
        let q = self.search_query.trim().to_lowercase();
        let mut workspaces: Vec<(String, String)> = Vec::new();
        for s in &self.sessions {
            let gkey = if s.workspace_root.is_empty() {
                s.cwd.clone()
            } else {
                s.workspace_root.clone()
            };
            if gkey.is_empty() || workspaces.iter().any(|(k, _)| k == &gkey) {
                continue;
            }
            workspaces.push((gkey.clone(), path_basename(&gkey)));
        }
        let mut items: Vec<SearchItem> = Vec::new();
        if q.is_empty() {
            for (gkey, name) in workspaces.iter().take(3) {
                items.push(SearchItem::Workspace {
                    gkey: gkey.clone(),
                    name: name.clone(),
                });
            }
        } else {
            let qpath = q.replace('\\', "/");
            let mut matched = 0usize;
            for (gkey, name) in &workspaces {
                if name.to_lowercase().contains(&q)
                    || gkey.to_lowercase().replace('\\', "/").contains(&qpath)
                {
                    items.push(SearchItem::Workspace {
                        gkey: gkey.clone(),
                        name: name.clone(),
                    });
                    matched += 1;
                    if matched >= 50 {
                        break;
                    }
                }
            }
        }
        let mut session_count = 0usize;
        for s in &self.sessions {
            if !q.is_empty() {
                let ws_root = if s.workspace_root.is_empty() {
                    &s.cwd
                } else {
                    &s.workspace_root
                };
                let ws_name = path_basename(ws_root);
                if !(s.title.to_lowercase().contains(&q)
                    || s.last_prompt.to_lowercase().contains(&q)
                    || ws_name.to_lowercase().contains(&q))
                {
                    continue;
                }
            }
            items.push(SearchItem::Session(s.id.clone()));
            session_count += 1;
            if session_count >= 200 {
                break;
            }
        }
        items
    }

    pub fn activate_search_item(&mut self, item: &SearchItem, cx: &mut Context<Self>) {
        match item {
            SearchItem::Workspace { gkey, .. } => {
                self.search_open = false;
                self.list_mode_flat = false;
                self.sessions_section_collapsed = false;
                self.collapsed_groups.remove(gkey);
                self.highlight_ws = Some(gkey.clone());
                self.pending_locate_ws = Some(gkey.clone());
                cx.notify();
            }
            SearchItem::Session(id) => {
                self.search_open = false;
                if let Some(row) = self.sessions.iter().find(|s| &s.id == id).cloned() {
                    let gkey = if row.workspace_root.is_empty() {
                        row.cwd.clone()
                    } else {
                        row.workspace_root.clone()
                    };
                    self.side_tab = if row.archived {
                        SideTab::Done
                    } else {
                        SideTab::Running
                    };
                    self.list_mode_flat = false;
                    self.sessions_section_collapsed = false;
                    self.collapsed_groups.remove(&gkey);
                    self.highlight_ws = Some(gkey.clone());
                    self.pending_locate_ws = Some(gkey);
                }
                self.open_session(id.clone(), cx);
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationPanePayload {
    pub text: String,
    pub edit_text: Option<String>,
    pub delivery: Option<String>,
    pub turn_id: Option<String>,
    pub turn_index: Option<usize>,
    pub snapshot: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationPaneSessionRecord {
    pub id: String,
    pub updated_at: Option<String>,
    pub context_tokens: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationPaneTask {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub run_in_background: bool,
    pub parent_tool_call_id: Option<String>,
    pub agent_id: Option<String>,
    pub model: Option<String>,
    pub thinking_effort: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationPaneQueuedItem {
    pub id: String,
    pub source: String,
    pub text: String,
    pub edit_text: Option<String>,
    pub snapshot: Option<Value>,
}

pub trait ConversationPaneHost {
    fn session_id(&self) -> Option<String>;
    fn active_session_id(&self) -> Option<String>;
    fn active_workspace_id(&self) -> Option<String>;
    fn host_blocked(&self) -> bool;
    fn gate_submit_for_trust(&mut self) -> bool;
    fn sessions(&self) -> Vec<ConversationPaneSessionRecord>;
    fn last_turn_updated_at(&self) -> Option<String>;
    fn turns_len(&self) -> usize;
    fn tasks(&self) -> Vec<ConversationPaneTask>;
    fn model_display(&self, model: Option<&str>) -> Option<String>;
    fn subagent_effort(&self, effort: Option<&str>) -> Option<String>;
    fn external_sync_enabled(&self) -> bool;
    fn set_external_sync_enabled(&mut self, enabled: bool);
    fn takeover_external_session(&mut self, sid: Option<&str>);
    fn reject_trust(&mut self);
    fn any_overlay_open(&self) -> bool;
    fn has_composer(&self) -> bool;
    fn composer_popup_open(&self) -> bool;
    fn composer_is_empty(&self) -> bool;
    fn composer_load_for_edit(&mut self, text: &str, snapshot: Option<&Value>) -> bool;
    fn composer_optimize_draft(&mut self, text: Option<&str>) -> bool;
    fn composer_insert_quote(&mut self, quote: &str, comment: Option<&str>, source: Option<&str>) -> bool;
    fn composer_insert_path_mention(&mut self, path: &str, kind: &str) -> bool;
    fn composer_insert_screenshot_annotation(&mut self, file_name: &str, comment: &str) -> bool;
    fn composer_add_files(&mut self, files: &[String]) -> bool;
    fn composer_clear_after_dispatch(&mut self, expected_snapshot: Option<&Value>);
    fn composer_focus(&mut self);
    fn follow_after_user_action(&mut self);
    fn emit_submit(&mut self, payload: &ConversationPanePayload);
    fn emit_steer(&mut self, payload: &ConversationPanePayload);
    fn emit_command(&mut self, payload: &ConversationPanePayload);
    fn emit_edit_message(&mut self, payload: &ConversationPanePayload);
    fn emit_interrupt(&mut self);
    fn emit_select_workspace(&mut self, id: &str);
    fn maybe_intercept_cache_hint(&mut self, payload: &ConversationPanePayload) -> bool;
    fn unqueue(&mut self, id: &str) -> bool;
    fn insert_queued(&mut self, id: &str);
    fn respond_question(&mut self, qid: &str, response: &Value);
    fn respond_approval(&mut self, id: &str, decision: &str, scope: Option<&str>, feedback: Option<&str>);
    fn fork_session(&mut self, sid: &str, turn_index: usize);
    fn press_esc_interrupt(&mut self);
    fn reset_esc_interrupt(&mut self);
    fn on_transcript_key_down(&mut self, key: &str);
    fn focus_search_input(&mut self);
    fn restore_search_focus(&mut self);
    fn track(&mut self, event: &str);
    fn notify_warning(&mut self, key: &str);
    fn notify_success_toast(&mut self, key: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopConversationPaneHost {
    pub session_id: Option<String>,
    pub active_session_id: Option<String>,
    pub active_workspace_id: Option<String>,
    pub host_blocked: bool,
    pub external_sync: bool,
    pub warnings: Vec<String>,
    pub toasts: Vec<String>,
}

impl ConversationPaneHost for DesktopConversationPaneHost {
    fn session_id(&self) -> Option<String> { self.session_id.clone() }
    fn active_session_id(&self) -> Option<String> { self.active_session_id.clone() }
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace_id.clone() }
    fn host_blocked(&self) -> bool { self.host_blocked }
    fn gate_submit_for_trust(&mut self) -> bool { !self.host_blocked }
    fn sessions(&self) -> Vec<ConversationPaneSessionRecord> { Vec::new() }
    fn last_turn_updated_at(&self) -> Option<String> { None }
    fn turns_len(&self) -> usize { 0 }
    fn tasks(&self) -> Vec<ConversationPaneTask> { Vec::new() }
    fn model_display(&self, model: Option<&str>) -> Option<String> { model.map(str::to_string) }
    fn subagent_effort(&self, effort: Option<&str>) -> Option<String> { effort.map(str::to_string) }
    fn external_sync_enabled(&self) -> bool { self.external_sync }
    fn set_external_sync_enabled(&mut self, enabled: bool) { self.external_sync = enabled; }
    fn takeover_external_session(&mut self, _sid: Option<&str>) {}
    fn reject_trust(&mut self) {}
    fn any_overlay_open(&self) -> bool { false }
    fn has_composer(&self) -> bool { true }
    fn composer_popup_open(&self) -> bool { false }
    fn composer_is_empty(&self) -> bool { true }
    fn composer_load_for_edit(&mut self, _text: &str, _snapshot: Option<&Value>) -> bool { false }
    fn composer_optimize_draft(&mut self, _text: Option<&str>) -> bool { false }
    fn composer_insert_quote(&mut self, _quote: &str, _comment: Option<&str>, _source: Option<&str>) -> bool { false }
    fn composer_insert_path_mention(&mut self, _path: &str, _kind: &str) -> bool { false }
    fn composer_insert_screenshot_annotation(&mut self, _file_name: &str, _comment: &str) -> bool { false }
    fn composer_add_files(&mut self, _files: &[String]) -> bool { false }
    fn composer_clear_after_dispatch(&mut self, _expected_snapshot: Option<&Value>) {}
    fn composer_focus(&mut self) {}
    fn follow_after_user_action(&mut self) {}
    fn emit_submit(&mut self, _payload: &ConversationPanePayload) {}
    fn emit_steer(&mut self, _payload: &ConversationPanePayload) {}
    fn emit_command(&mut self, _payload: &ConversationPanePayload) {}
    fn emit_edit_message(&mut self, _payload: &ConversationPanePayload) {}
    fn emit_interrupt(&mut self) {}
    fn emit_select_workspace(&mut self, _id: &str) {}
    fn maybe_intercept_cache_hint(&mut self, _payload: &ConversationPanePayload) -> bool { false }
    fn unqueue(&mut self, _id: &str) -> bool { false }
    fn insert_queued(&mut self, _id: &str) {}
    fn respond_question(&mut self, _qid: &str, _response: &Value) {}
    fn respond_approval(&mut self, _id: &str, _decision: &str, _scope: Option<&str>, _feedback: Option<&str>) {}
    fn fork_session(&mut self, _sid: &str, _turn_index: usize) {}
    fn press_esc_interrupt(&mut self) {}
    fn reset_esc_interrupt(&mut self) {}
    fn on_transcript_key_down(&mut self, _key: &str) {}
    fn focus_search_input(&mut self) {}
    fn restore_search_focus(&mut self) {}
    fn track(&mut self, event: &str) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, json!({}));
    }
    fn notify_warning(&mut self, key: &str) { self.warnings.push(key.to_string()); }
    fn notify_success_toast(&mut self, key: &str) { self.toasts.push(key.to_string()); }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationPaneState {
    pub taking_over_external: bool,
    pub trust_gate_open: bool,
    pub ws_pick_open: bool,
    pub ws_pick_up: bool,
    pub ws_pick_max_height: Option<String>,
    pub workspace_query: String,
    pub dock_panel: Option<String>,
    pub transcript_search_open: bool,
    pub history_selection: bool,
    pub has_search_pre_focus: bool,
    pub queue_actions: std::collections::BTreeSet<String>,
    pub withdrawn_edits: std::collections::BTreeMap<String, ConversationPaneQueuedItem>,
    pub last_pointer_in_preview: bool,
    pub chat_dock_bound: bool,
}

impl ConversationPaneState {
    pub fn toggle_external_sync(&self, host: &mut dyn ConversationPaneHost) {
        let next = !host.external_sync_enabled();
        host.set_external_sync_enabled(next);
    }

    pub fn takeover_external(&mut self, host: &mut dyn ConversationPaneHost) {
        if self.taking_over_external {
            return;
        }
        self.taking_over_external = true;
        let sid = host.session_id();
        host.takeover_external_session(sid.as_deref());
        self.taking_over_external = false;
    }

    pub fn active_session_record(&self, host: &dyn ConversationPaneHost) -> Option<ConversationPaneSessionRecord> {
        let sid = host.session_id()?;
        host.sessions().into_iter().find(|s| s.id == sid)
    }

    pub fn last_turn_updated_at(&self, host: &dyn ConversationPaneHost) -> Option<String> {
        host.last_turn_updated_at()
            .or_else(|| self.active_session_record(host).and_then(|s| s.updated_at))
    }

    pub fn gate_submit(&self, host: &mut dyn ConversationPaneHost) -> bool {
        !host.host_blocked() && host.gate_submit_for_trust()
    }

    pub fn on_reject_trust(&mut self, host: &mut dyn ConversationPaneHost, is_empty_draft: bool) {
        self.trust_gate_open = false;
        if is_empty_draft {
            host.reject_trust();
        }
    }

    pub fn close_ws_pick(&mut self, _restore_focus: bool) {
        self.ws_pick_open = false;
    }

    pub fn ws_panel_items(&self, count: usize) -> Vec<usize> {
        (0..count).collect()
    }

    pub fn focus_ws_item(&self, current: Option<usize>, len: usize, key: &str) -> Option<usize> {
        if len == 0 {
            return None;
        }
        match key {
            "ArrowDown" => Some(current.map(|i| (i + 1) % len).unwrap_or(0)),
            "ArrowUp" => Some(current.map(|i| (i + len - 1) % len).unwrap_or(len - 1)),
            "Home" => Some(0),
            "End" => Some(len - 1),
            _ => None,
        }
    }

    pub fn on_ws_panel_keydown(&mut self, key: &str, current: Option<usize>, len: usize) -> Option<usize> {
        if key == "Escape" {
            self.close_ws_pick(true);
            return None;
        }
        if key == "Tab" {
            return None;
        }
        self.focus_ws_item(current, len, key)
    }

    pub fn toggle_ws_pick(&mut self, above_px: f64, below_px: f64) {
        if self.ws_pick_open {
            self.close_ws_pick(false);
            return;
        }
        self.ws_pick_up = above_px > below_px;
        let available = (if self.ws_pick_up { above_px } else { below_px }).floor().max(0.0) as i64;
        self.ws_pick_max_height = Some(format!("min(calc(var(--space-8) * 10), {available}px)"));
        self.ws_pick_open = true;
    }

    pub fn pick_workspace(&mut self, host: &mut dyn ConversationPaneHost, id: &str, blocked: bool) {
        if blocked {
            return;
        }
        self.ws_pick_open = false;
        if host.active_workspace_id().as_deref() != Some(id) {
            host.emit_select_workspace(id);
        }
    }

    pub fn load_composer_for_edit(
        &self,
        host: &mut dyn ConversationPaneHost,
        value: &str,
        snapshot: Option<&Value>,
    ) -> bool {
        if !host.has_composer() {
            return false;
        }
        host.composer_load_for_edit(value, snapshot)
    }

    pub fn optimize_composer_draft(&self, host: &mut dyn ConversationPaneHost, value: Option<&str>) -> bool {
        host.composer_optimize_draft(value)
    }

    pub fn insert_composer_quote(
        &self,
        host: &mut dyn ConversationPaneHost,
        quote: &str,
        comment: Option<&str>,
        source: Option<&str>,
    ) -> bool {
        host.composer_insert_quote(quote, comment, source)
    }

    pub fn insert_composer_path_mention(
        &self,
        host: &mut dyn ConversationPaneHost,
        path: &str,
        kind: &str,
    ) -> bool {
        host.composer_insert_path_mention(path, kind)
    }

    pub fn insert_screenshot_annotation(
        &self,
        host: &mut dyn ConversationPaneHost,
        file_name: &str,
        comment: &str,
    ) -> bool {
        host.composer_insert_screenshot_annotation(file_name, comment)
    }

    pub fn add_composer_files(&self, host: &mut dyn ConversationPaneHost, files: &[String]) -> bool {
        host.composer_add_files(files)
    }

    pub fn has_insertable_composer(&self, host: &dyn ConversationPaneHost) -> bool {
        host.has_composer()
    }

    pub fn is_composer_empty(&self, host: &dyn ConversationPaneHost) -> bool {
        !host.has_composer() || host.composer_is_empty()
    }

    pub fn clear_composer_after_dispatch(&self, host: &mut dyn ConversationPaneHost, expected_snapshot: Option<&Value>) {
        host.composer_clear_after_dispatch(expected_snapshot);
    }

    pub fn resolve_agent_task_id(&self, host: &dyn ConversationPaneHost, tool_call_id: &str) -> Option<String> {
        let all = host.tasks();
        if let Some(t) = all
            .iter()
            .find(|tk| tk.id == tool_call_id)
            .or_else(|| all.iter().find(|tk| tk.parent_tool_call_id.as_deref() == Some(tool_call_id)))
        {
            if let Some(aid) = &t.agent_id {
                return Some(aid.clone());
            }
        }
        let unmapped: Vec<_> = all
            .iter()
            .filter(|tk| tk.kind == "subagent" && tk.parent_tool_call_id.is_none() && tk.agent_id.is_some())
            .collect();
        if unmapped.len() == 1 {
            return unmapped[0].agent_id.clone();
        }
        None
    }

    pub fn resolve_agent_model(
        &self,
        host: &dyn ConversationPaneHost,
        tool_call_id: &str,
        agent_id: Option<&str>,
    ) -> Option<(Option<String>, Option<String>)> {
        let target = agent_id
            .map(str::to_string)
            .or_else(|| self.resolve_agent_task_id(host, tool_call_id))?;
        let task = host
            .tasks()
            .into_iter()
            .find(|tk| tk.agent_id.as_deref() == Some(&target) || tk.id == target);
        let display = host.model_display(task.as_ref().and_then(|t| t.model.as_deref()));
        let effort = host.subagent_effort(task.as_ref().and_then(|t| t.thinking_effort.as_deref()));
        if display.is_none() && effort.is_none() {
            None
        } else {
            Some((display, effort))
        }
    }

    pub fn resolve_agent_task_state(
        &self,
        host: &dyn ConversationPaneHost,
        tool_call_id: &str,
        agent_id: Option<&str>,
    ) -> Option<String> {
        let all = host.tasks();
        if let Some(t) = all.iter().find(|tk| tk.parent_tool_call_id.as_deref() == Some(tool_call_id)) {
            return Some(t.state.clone());
        }
        let aid = agent_id?;
        all.into_iter()
            .find(|tk| (tk.agent_id.as_deref() == Some(aid) || tk.id == aid) && tk.parent_tool_call_id.is_none())
            .map(|t| t.state)
    }

    pub fn resolve_detachable_task(&self, host: &dyn ConversationPaneHost, tool_call_id: &str) -> bool {
        host.tasks().iter().any(|tk| {
            tk.parent_tool_call_id.as_deref() == Some(tool_call_id)
                && tk.state == "run"
                && !tk.run_in_background
        })
    }

    pub fn toggle_dock_panel(&mut self, panel: &str) {
        if self.dock_panel.as_deref() == Some(panel) {
            self.dock_panel = None;
        } else {
            self.dock_panel = Some(panel.to_string());
        }
    }

    pub fn close_dock_panel(&mut self) {
        self.dock_panel = None;
    }

    pub fn focus_goal(&mut self, has_goal: bool, has_pending_question: bool, has_pending_approval: bool) {
        if has_goal && !has_pending_question && !has_pending_approval {
            self.dock_panel = Some("goal".to_string());
        }
    }

    pub fn toc_title(&self, title: &str) -> String {
        title.trim().to_string()
    }

    pub fn open_transcript_search(&mut self, host: &mut dyn ConversationPaneHost) {
        if host.turns_len() == 0 {
            return;
        }
        if self.transcript_search_open {
            host.focus_search_input();
            return;
        }
        self.has_search_pre_focus = true;
        self.transcript_search_open = true;
        host.track("search_opened");
    }

    pub fn close_transcript_search(&mut self, host: &mut dyn ConversationPaneHost) {
        if self.has_search_pre_focus {
            host.restore_search_focus();
        }
        self.has_search_pre_focus = false;
        self.transcript_search_open = false;
    }

    pub fn bind_chat_dock(&mut self, attached: bool) {
        self.chat_dock_bound = attached;
    }

    pub fn submit_composer_payload(&self, host: &mut dyn ConversationPaneHost, payload: &ConversationPanePayload) {
        host.follow_after_user_action();
        host.emit_submit(payload);
    }

    pub fn deliver_composer_submit(&self, host: &mut dyn ConversationPaneHost, payload: &ConversationPanePayload) {
        if host.maybe_intercept_cache_hint(payload) {
            return;
        }
        self.submit_composer_payload(host, payload);
    }

    pub fn handle_composer_submit(&self, host: &mut dyn ConversationPaneHost, payload: &ConversationPanePayload) {
        self.deliver_composer_submit(host, payload);
    }

    pub fn handle_composer_steer(&self, host: &mut dyn ConversationPaneHost, payload: &ConversationPanePayload) {
        host.follow_after_user_action();
        host.emit_steer(payload);
    }

    pub fn handle_composer_command(&self, host: &mut dyn ConversationPaneHost, payload: &ConversationPanePayload) {
        if payload.delivery.is_some() {
            host.follow_after_user_action();
        }
        host.emit_command(payload);
    }

    pub fn handle_edit_message(&self, host: &mut dyn ConversationPaneHost, payload: &ConversationPanePayload) {
        host.follow_after_user_action();
        host.emit_edit_message(payload);
    }

    pub fn restore_queue_edit(&mut self, host: &mut dyn ConversationPaneHost) {
        let Some(sid) = host.session_id() else {
            return;
        };
        if host.active_session_id().as_deref() != Some(&sid) {
            return;
        }
        let Some(item) = self.withdrawn_edits.get(&sid).cloned() else {
            return;
        };
        if !self.has_insertable_composer(host) || !self.is_composer_empty(host) {
            host.notify_warning("composer.queueDraftBusy");
            return;
        }
        let text = item.edit_text.as_deref().unwrap_or(&item.text);
        if self.load_composer_for_edit(host, text, item.snapshot.as_ref()) {
            self.withdrawn_edits.remove(&sid);
        }
    }

    pub fn handle_queue_action(
        &mut self,
        host: &mut dyn ConversationPaneHost,
        queued: &[ConversationPaneQueuedItem],
        id: &str,
        action: &str,
    ) {
        let Some(sid) = host.session_id() else {
            return;
        };
        let Some(item) = queued.iter().find(|q| q.id == id).cloned() else {
            return;
        };
        if host.active_session_id().as_deref() != Some(&sid)
            || self.queue_actions.contains(&sid)
            || item.source == "sending"
        {
            return;
        }
        if action == "edit"
            && (self.withdrawn_edits.contains_key(&sid)
                || !self.has_insertable_composer(host)
                || !self.is_composer_empty(host))
        {
            host.notify_warning("composer.queueDraftBusy");
            return;
        }
        self.queue_actions.insert(sid.clone());
        if action == "insert" {
            host.insert_queued(id);
        } else if host.unqueue(id) && action == "edit" {
            self.withdrawn_edits.insert(sid.clone(), item);
            if host.session_id().as_deref() == Some(&sid)
                && host.active_session_id().as_deref() == Some(&sid)
            {
                self.restore_queue_edit(host);
            }
        }
        self.queue_actions.remove(&sid);
    }

    pub fn insert_queue_head(&mut self, host: &mut dyn ConversationPaneHost, queued: &[ConversationPaneQueuedItem]) {
        if let Some(head) = queued.first() {
            self.handle_queue_action(host, queued, &head.id, "insert");
        }
    }

    pub fn handle_question_answer(&self, host: &mut dyn ConversationPaneHost, qid: &str, resp: &Value) {
        host.follow_after_user_action();
        host.respond_question(qid, resp);
    }

    pub fn handle_approval(
        &self,
        host: &mut dyn ConversationPaneHost,
        id: Option<&str>,
        decision: &str,
        scope: Option<&str>,
        feedback: Option<&str>,
    ) {
        if let Some(id) = id {
            if !id.is_empty() {
                host.respond_approval(id, decision, scope, feedback);
            }
        }
    }

    pub fn handle_resume_turn(&self, host: &mut dyn ConversationPaneHost, resume_text: &str) {
        if !self.gate_submit(host) {
            return;
        }
        host.follow_after_user_action();
        host.emit_submit(&ConversationPanePayload {
            text: resume_text.to_string(),
            ..ConversationPanePayload::default()
        });
    }

    pub fn handle_fork_turn(&self, host: &mut dyn ConversationPaneHost, turn_index: usize) {
        if let Some(sid) = host.session_id() {
            host.fork_session(&sid, turn_index);
        }
    }

    pub fn handle_interrupt(&self, host: &mut dyn ConversationPaneHost) {
        host.reset_esc_interrupt();
        host.emit_interrupt();
    }

    pub fn composer_popup_open(&self, host: &dyn ConversationPaneHost) -> bool {
        host.composer_popup_open()
    }

    pub fn on_document_pointer_down(&mut self, in_preview: bool) {
        self.last_pointer_in_preview = in_preview;
    }

    pub fn on_transcript_selection_change(&mut self, is_collapsed: bool) {
        if is_collapsed {
            self.history_selection = false;
        }
    }

    pub fn select_all_region(&mut self, in_preview: bool) -> &'static str {
        if in_preview || self.last_pointer_in_preview {
            "panel"
        } else {
            self.history_selection = true;
            "chat"
        }
    }

    pub fn on_key_down(
        &mut self,
        host: &mut dyn ConversationPaneHost,
        key: &str,
        in_terminal: bool,
        interruptible: bool,
        is_find: bool,
        is_select_all: bool,
        is_editable: bool,
        is_repeat: bool,
        is_composing: bool,
    ) -> bool {
        if in_terminal {
            return false;
        }
        host.on_transcript_key_down(key);
        let overlay = host.any_overlay_open();
        if key == "Escape" && !overlay && !self.composer_popup_open(host) && !is_repeat && !is_composing {
            if interruptible {
                host.press_esc_interrupt();
                return true;
            }
            return false;
        }
        if is_find && !overlay && host.turns_len() > 0 {
            self.open_transcript_search(host);
            return true;
        }
        if is_select_all && !overlay && !is_editable {
            let _ = self.select_all_region(false);
            return true;
        }
        false
    }

    pub fn focus_composer(&self, host: &mut dyn ConversationPaneHost) {
        host.composer_focus();
    }

    pub fn notify_undone(&self, host: &mut dyn ConversationPaneHost) {
        host.notify_success_toast("conversation.undone");
    }
}
