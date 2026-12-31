//! Desktop methods ported from renderer/components/Sidebar.rs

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

    pub fn session_mentions_enabled(&self) -> bool {
        if let Some(feats) = self
            .meta_info
            .as_ref()
            .and_then(|m| m.get("experimental_features"))
            .and_then(Value::as_array)
        {
            if let Some(f) = feats
                .iter()
                .find(|f| f.get("id").and_then(Value::as_str) == Some("session_mentions"))
            {
                return f.get("enabled").and_then(Value::as_bool) == Some(true);
            }
        }
        read_local_json_for_init()
            .get("sessionMentions")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn sidebar_tabs_enabled(&self) -> bool {
        if let Some(feats) = self
            .meta_info
            .as_ref()
            .and_then(|m| m.get("experimental_features"))
            .and_then(Value::as_array)
        {
            if let Some(f) = feats
                .iter()
                .find(|f| f.get("id").and_then(Value::as_str) == Some("sidebar_multi_tab"))
            {
                return f.get("enabled").and_then(Value::as_bool) == Some(true);
            }
        }
        read_local_json_for_init()
            .get("sidebarMultiTab")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn mention_session_candidates(&self, query: &str) -> Vec<(String, String)> {
        if !self.session_mentions_enabled() {
            return Vec::new();
        }
        let q = query.trim().to_lowercase();
        let active_ws = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| s.workspace_id.clone())
            .unwrap_or_default();
        let mut eligible: Vec<&SessionRow> = self
            .sessions
            .iter()
            .filter(|s| {
                !s.archived
                    && !s.workspace_id.is_empty()
                    && self.selected.as_ref() != Some(&s.id)
            })
            .collect();
        eligible.sort_by_key(|s| if s.workspace_id == active_ws && !active_ws.is_empty() { 0 } else { 1 });
        let mut ranked: Vec<(i64, usize, &SessionRow)> = Vec::new();
        for (ix, row) in eligible.iter().enumerate() {
            let tier = if q.is_empty() {
                4
            } else {
                let title = session_mention_title_of(row).to_lowercase();
                let ws_root = if row.workspace_root.is_empty() {
                    &row.cwd
                } else {
                    &row.workspace_root
                };
                let ws_name = path_basename(ws_root).to_lowercase();
                if row.id.to_lowercase() == q {
                    5
                } else if title.starts_with(&q) {
                    4
                } else if title.contains(&q) {
                    3
                } else if row.last_prompt.to_lowercase().contains(&q) {
                    2
                } else if ws_name.contains(&q) {
                    1
                } else {
                    0
                }
            };
            if tier > 0 {
                ranked.push((tier, ix, row));
            }
        }
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        ranked
            .into_iter()
            .take(50)
            .map(|(_, _, row)| (row.id.clone(), session_mention_title_of(row)))
            .collect()
    }

    pub fn clear_side_for_session(&mut self, id: &str) {
        self.side_snapshots.remove(id);
        if self.side_session.as_deref() == Some(id) {
            self.side_agent = None;
            self.side_session = None;
            self.side_opening_for = None;
            self.side_view = json!({ "turns": [], "hasMore": false });
            self.side_loaded = false;
            self.side_error = None;
            self.side_sending = false;
            self.side_inflight_attachments.clear();
            self.side_inflight_skills.clear();
        }
    }

    pub fn delete_session(&mut self, id: String, cx: &mut Context<Self>) {
        self.forget_session_tasks(&id);
        let (remove_wt, delete_branch) = self
            .sessions
            .iter()
            .find(|s| s.id == id)
            .map(|s| {
                let has_wt = s
                    .worktree
                    .as_ref()
                    .and_then(|w| w.get("path"))
                    .and_then(Value::as_str)
                    .is_some();
                (has_wt, has_wt && self.wt_delete_branch)
            })
            .unwrap_or((false, false));
        let _ = self
            .cmd_tx
            .send(UiCmd::DeleteSession(id.clone(), remove_wt, delete_branch));
        let deleted_ids = crate::packages::app_client::src::composables::useStoreHooks::on_session_deleted_locally(
            &id,
            self.selected.as_deref(),
        );
        if deleted_ids.iter().any(|s| s == &id) {
            let _ = self.cmd_tx.send(UiCmd::ClearSession);
            self.selected = None;
            self.lines = Vec::new();
            self.view = json!({ "turns": [], "hasMore": false });
            self.loaded = false;
            self.pending = None;
            self.is_running = false;
            self.agents = vec!["main".to_string()];
            self.agent_views.clear();
            self.agent_loaded.clear();
            self.view_agent = "main".to_string();
            self.last_prompt_id = None; self.last_prompt_session = None;
            self.prediction = None;
            self.rating = None;
            self.reset_session_transient(true);
            self.kill_terminal();
        }
        if self.term_bucket_key == id {
            let active_id = self.term_active_tab_id;
            for tid in self.term_tabs.clone() {
                self.term_tab_shells.remove(&tid);
                self.term_tab_cwds.remove(&tid);
                self.term_tab_pids.remove(&tid);
                self.term_tab_ssh.remove(&tid);
                if tid != active_id {
                    if let Some(mut snap) = self.term_tab_store.remove(&tid) {
                        if let Some(mut child) = snap.child.take() {
                            let _ = child.kill();
                        }
                    }
                }
            }
            self.term_tabs.clear();
        } else if let Some((tabs, _active, _)) = self.term_buckets.remove(id.as_str()) {
            for tid in tabs {
                self.term_tab_shells.remove(&tid);
                self.term_tab_cwds.remove(&tid);
                self.term_tab_pids.remove(&tid);
                self.term_tab_ssh.remove(&tid);
                if let Some(mut snap) = self.term_tab_store.remove(&tid) {
                    if let Some(mut child) = snap.child.take() {
                        let _ = child.kill();
                    }
                }
            }
        }
        self.clear_side_for_session(&id);
        self.unread.remove(&id);
        self.last_seen.remove(&id);
        self.pinned.retain(|p| p != &id);
        self.save_ui_state();
        self.ui_pref_note_pin(&id);
        cx.notify();
    }

    pub fn open_session(&mut self, id: String, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(id.as_str()) {
            self.attachment_generation = self.attachment_generation.wrapping_add(1);
            self.uploads_in_flight = 0;
            self.cancel_prompt_optimization();
        }
        if let Some(row) = self.sessions.iter().find(|s| s.id == id) {
            if !row.updated_at.is_empty() {
                self.last_seen.insert(id.clone(), row.updated_at.clone());
            }
        }
        let open_row_perm = self
            .sessions
            .iter()
            .find(|s| s.id == id)
            .map(|r| r.perm_mode.clone());
        if let Some(m) = open_row_perm.filter(|m| !m.is_empty()) {
            self.perm_fold_daemon_mode(&id, &m);
        }
        if let Some(Some(def_mode)) =
            crate::packages::app_client::src::composables::usePermissionDefaults::observe_daemon_permission_default(
                self.settings_data.get("config"),
            )
        {
            if !def_mode.is_empty() && self.perm_mode.is_empty() {
                self.perm_mode = def_mode;
            }
        }
        self.perm_mode = self
            .perm_for_session(&id)
            .unwrap_or_else(|| self.perm_resolved_default());
        if let Some(row) = self.sessions.iter().find(|s| s.id == id) {
            self.swarm_on = row.swarm_mode;
            self.tower_on = row.tower_mode;
            self.spec_on = row.spec_mode;
            self.hello_on = row.hello_world_mode;
        }
        if crate::packages::app_client::src::composables::usePageEvents::should_clear_active_unread(
            Some(id.as_str()),
            self.unread.get(&id).copied().unwrap_or(false),
            Some("visible"),
        ) {
            self.unread.insert(id.clone(), false);
        }
        crate::packages::app_client::src::composables::useSessionSelection::notify_session_prefetch(&id);
        self.save_ui_state();
        let prev_selected = self.selected.clone();
        if prev_selected.as_deref() != Some(id.as_str()) {
            self.panel_keyed_save_active(Some(cx));
            self.capture_panel_snapshot();
        }
        self.selected = Some(id.clone());
        if prev_selected.as_deref() != Some(id.as_str()) {
            let key = id.clone();
            self.restore_panel_snapshot(&key);
        }
        self.panel_keyed_restore_active(false);
        self.lines = Vec::new();
        self.view = json!({ "turns": [], "hasMore": false });
        self.loaded = false;
        self.pending = None;
        self.goal_judge = None;
        self.goal_completed_pending = false;
        self.goal_promotion_requested = false;
        self.goal_promoting_id = None;
        self.goal_promote_confirm_id = None;
        self.approving = false;
        self.approval_minimized = false;
        self.approval_feedback_open = false;
        self.approval_expanded = false;
        self.approval_browser_details = false;
        self.approval_pending = String::new();
        self.queued_prompts = Vec::new();
        self.ctx_from_usage = false;
        self.ctx_tokens = 0;
        self.ctx_max = 0;
        self.thinking_started_at = None;
        self.side_running = false;
        if prev_selected.as_deref() != Some(id.as_str()) {
            if let (Some(agent), Some(prev)) = (self.side_agent.clone(), prev_selected.clone()) {
                self.stash_side_chat_draft(cx);
                self.side_esc_armed_until = None;
                let cur_input = self.side_input.read(cx).value().to_string();
                let entry = self.side_snapshots.entry(prev.clone()).or_default();
                if self.side_active_ix < entry.len() {
                    entry[self.side_active_ix] = (agent, self.side_view.clone(), cur_input);
                } else {
                    entry.push((agent, self.side_view.clone(), cur_input));
                }
            }
            self.side_agent = None;
            self.side_session = None;
            self.side_opening_for = None;
            self.side_view = json!({ "turns": [], "hasMore": false });
            self.side_loaded = false;
            self.side_error = None;
            self.side_close_pending = false;
            if let Some(entries) = self.side_snapshots.get(&id).cloned() {
                if !entries.is_empty() {
                    let ix = entries.len() - 1;
                    self.side_active_ix = ix;
                    let (agent, view, input_text) = entries[ix].clone();
                    let restored_text = self.side_chat_draft_prefill(&agent, &input_text);
                    self.side_agent = Some(agent);
                    self.side_session = Some(id.clone());
                    self.side_view = view;
                    self.side_loaded = true;
                    self.agent_prefill_pending
                        .push((self.side_input.clone(), restored_text));
                }
            }
        }
        self.agents = vec!["main".to_string()];
        self.agent_views.clear();
        self.agent_loaded.clear();
        self.view_agent = "main".to_string();
        self.last_prompt_id = None; self.last_prompt_session = None;
        self.context_session = None;
        self.context_summary = None;
        self.context_items.clear();
        self.context_tools.clear();
        self.context_total = 0;
        self.context_has_more = false;
        self.context_loading_more = false;
        self.context_filter_roles.clear();
        self.context_tools_open = false;
        self.context_detail = None;
        self.context_detail_id.clear();
        self.context_detail_source = false;
        self.context_json_open.clear();
        self.context_json_expand.clear();
        self.context_nav_pending = None;
        self.context_error = None;
        self.goals.clear();
        self.highlight_ws = None;
        self.is_running = false;
        self.starting = false;
        self.at_bottom = true;
        self.pill_new = false;
        self.show_session_menu = false;
        self.renaming = false;
        self.kill_terminal();
        self.session_warnings.clear();
        self.cron_tasks.clear();
        self.cron_session = None;
        self.operations.clear();
        self.operations_session = None;
        self.prediction = None;
        self.prediction_for = None;
        self.slash_open = false;
        self.lock_blocked = false;
        if self.active_prediction_session.is_some()
            && self.active_prediction_session != self.selected
        {
            self.cancel_active_prediction("session");
        }
        if let (Some(prev), Some(rating)) = (prev_selected.clone(), self.rating.take()) {
            match rating {
                RatingPhase::Open { appearance_id, .. } => {
                    let _ = self.cmd_tx.send(UiCmd::RateReport(
                        prev,
                        json!({ "op": "abandon", "appearance_id": appearance_id }),
                    ));
                }
                RatingPhase::Pending { appearance_id, response, .. } => {
                    let _ = self.cmd_tx.send(UiCmd::RateReport(
                        prev,
                        json!({ "op": "respond", "appearance_id": appearance_id, "response": response }),
                    ));
                }
                RatingPhase::Thanks { .. } => {}
            }
        }
        self.composer_skills.clear();
        let _ = self.cmd_tx.send(UiCmd::FetchWarnings(id.clone()));
        let _ = self.cmd_tx.send(UiCmd::FetchComposerSkills(id.clone()));
        let _ = self.cmd_tx.send(UiCmd::FetchPluginCommands);
        let _ = self.cmd_tx.send(UiCmd::CronRefresh(id.clone()));
        self.trust_gate_open = false;
        self.fetch_active_trust(cx);
        let _ = self.cmd_tx.send(UiCmd::OpenSession(id));
        cx.notify();
    }

    pub fn commit_rename(&mut self, cx: &mut Context<Self>) {
        if !self.renaming {
            return;
        }
        self.renaming = false;
        let title = self.rename_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            cx.notify();
            return;
        }
        let Some(id) = self.selected.clone() else {
            cx.notify();
            return;
        };
        let current = self
            .sessions
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.title.clone())
            .unwrap_or_default();
        if title != current {
            if let Some(row) = self.sessions.iter_mut().find(|s| s.id == id) {
                row.title = title.clone();
            }
            let _ = self.cmd_tx.send(UiCmd::ProfileTitle(id, title, false));
        }
        cx.notify();
    }

    pub fn archive_session(&mut self, id: String, cx: &mut Context<Self>) {
        let _ = self.cmd_tx.send(UiCmd::ArchiveSession(id.clone()));
        let archived_reset = crate::packages::app_client::src::composables::useStoreHooks::on_sessions_archived_locally(
            &[id.clone()],
            self.selected.as_deref(),
        );
        let toast_keys = crate::packages::app_client::src::composables::useSessionToasts::archive_toast_body_keys(
            false,
            true,
            false,
        );
        if let Some(first_key) = toast_keys.first() {
            self.status = t(self.locale(), first_key).to_string();
        }
        if archived_reset.iter().any(|s| s == &id) {
            let _ = self.cmd_tx.send(UiCmd::ClearSession);
            self.selected = None;
            self.lines = Vec::new();
            self.view = json!({ "turns": [], "hasMore": false });
            self.loaded = false;
            self.pending = None;
            self.is_running = false;
            self.starting = false;
            self.agents = vec!["main".to_string()];
            self.agent_views.clear();
            self.agent_loaded.clear();
            self.view_agent = "main".to_string();
            self.last_prompt_id = None; self.last_prompt_session = None;
            self.reset_session_transient(true);
            self.kill_terminal();
        }
        self.clear_side_for_session(&id);
        self.unread.remove(&id);
        self.last_seen.remove(&id);
        self.pinned.retain(|p| p != &id);
        self.save_ui_state();
        self.ui_pref_note_pin(&id);
        cx.notify();
    }

    pub fn session_menu_card_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let sel_archived = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| s.archived)
            .unwrap_or(false);
        let sel_id_menu = self.selected.clone().unwrap_or_default();
        let pinned_sel = self.pinned.iter().any(|p| p == &sel_id_menu);
        let make_item = |label: &'static str, ix: usize, sel_id: String, cx: &mut Context<Self>| -> AnyElement {
            div()
                .id(("session-menu-item", ix))
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(label),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, window, cx| {
                        match label {
                            "重命名" => {
                                this.show_session_menu = false;
                                this.renaming = true;
                                let cur = this
                                    .sessions
                                    .iter()
                                    .find(|s| s.id == sel_id)
                                    .map(|s| s.title.clone())
                                    .unwrap_or_default();
                                let input = this.rename_input.clone();
                                input.update(cx, |state, cx| {
                                    state.set_value(&cur, window, cx);
                                });
                                cx.notify();
                            }
                            "置顶" | "取消置顶" => {
                                this.show_session_menu = false;
                                this.toggle_pin(&sel_id, cx);
                            }
                            "分叉会话" => {
                                this.show_session_menu = false;
                                let _ = this.cmd_tx.send(UiCmd::ForkSession(sel_id.clone()));
                                cx.notify();
                            }
                            "复制全部对话为 Markdown" => {
                                let mut segments: Vec<String> = Vec::new();
                                let mut cur_parts: Vec<String> = Vec::new();
                                macro_rules! flush_assistant {
                                    () => {
                                        if !cur_parts.is_empty() {
                                            segments.push(format!(
                                                "**Assistant**\n\n{}",
                                                cur_parts.join("\n\n")
                                            ));
                                            cur_parts.clear();
                                        }
                                    };
                                }
                                for l in &this.lines {
                                    match l.kind {
                                        0 => {
                                            flush_assistant!();
                                            let t = escape_markdown_text(l.text.trim());
                                            if !t.trim().is_empty() {
                                                segments.push(format!("**User**\n\n{t}"));
                                            }
                                        }
                                        1 => {
                                            if !l.text.trim().is_empty() {
                                                cur_parts
                                                    .push(escape_markdown_text(l.text.trim()));
                                            }
                                        }
                                        2 => {
                                            if !l.text.trim().is_empty() {
                                                let quoted = l
                                                    .text
                                                    .lines()
                                                    .map(|x| format!("> {x}"))
                                                    .collect::<Vec<_>>()
                                                    .join("\n");
                                                cur_parts.push(format!("> **Thinking**\n{quoted}"));
                                            }
                                        }
                                        3 => {
                                            if !l.tool_output.trim().is_empty() {
                                                cur_parts.push(format!(
                                                    "```\n[{}]\n{}\n```",
                                                    l.tool_name, l.tool_output
                                                ));
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                flush_assistant!();
                                let text = segments.join("\n\n---\n\n");
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                this.status = "已复制".into();
                                cx.notify();
                            }
                            "仅复制最终总结" => {
                                let text = this
                                    .lines
                                    .iter()
                                    .rev()
                                    .skip_while(|l| l.kind != 1)
                                    .find(|l| l.kind == 1 && !l.text.trim().is_empty())
                                    .map(|l| l.text.clone())
                                    .unwrap_or_default();
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                this.status = "已复制".into();
                                cx.notify();
                            }
                            "复制 Session ID" => {
                                cx.write_to_clipboard(ClipboardItem::new_string(sel_id.clone()));
                                this.status = "已复制".into();
                                cx.notify();
                            }
                            "复制 Session 链接" => {
                                cx.write_to_clipboard(ClipboardItem::new_string(format!(
                                    "kimi-code://sessions/{sel_id}"
                                )));
                                this.status = "已复制".into();
                                cx.notify();
                            }
                            "导出会话" => {
                                this.show_session_menu = false;
                                let _ = this.cmd_tx.send(UiCmd::ExportSession(sel_id.clone()));
                                cx.notify();
                            }
                            "移动到工作树…" => {
                                this.move_for = Some(sel_id.clone());
                                let wsid = this
                                    .sessions
                                    .iter()
                                    .find(|s| s.id == sel_id)
                                    .map(|s| s.workspace_id.clone())
                                    .unwrap_or_default();
                                if !wsid.is_empty() {
                                    let _ = this.cmd_tx.send(UiCmd::WorktreesFetch(wsid));
                                }
                                cx.notify();
                            }
                            "删除会话…" => {
                                this.pending_delete_id = Some(sel_id.clone());
                                this.wt_delete_branch = false;
                                this.wt_inspect = None;
                                this.wt_inspect_path = String::new();
                                if let Some(wt_path) = this
                                    .sessions
                                    .iter()
                                    .find(|s| s.id == sel_id)
                                    .and_then(|s| {
                                        s.worktree
                                            .as_ref()
                                            .and_then(|w| w.get("path"))
                                            .and_then(Value::as_str)
                                            .map(|p| p.to_string())
                                    })
                                {
                                    if !wt_path.is_empty() {
                                        this.wt_inspect_path = wt_path.clone();
                                        let _ = this
                                            .cmd_tx
                                            .send(UiCmd::InspectWorktrees(vec![wt_path]));
                                    }
                                }
                                this.show_session_menu = false;
                                cx.notify();
                            }
                            "重新加载会话" => {
                                this.open_session(sel_id.clone(), cx);
                            }
                            "恢复进行中" => {
                                this.show_session_menu = false;
                                let _ = this.cmd_tx.send(UiCmd::RestoreSession(sel_id.clone()));
                                cx.notify();
                            }
                            "标记为完成" | "归档会话" => {
                                this.archive_session(sel_id.clone(), cx);
                            }
                            _ => {}
                        }
                    }),
                )
                .into_any_element()
        };
        let mut menu_items: Vec<AnyElement> = Vec::new();
        let mut mix: usize = 0;
        let push_sep = |items: &mut Vec<AnyElement>| {
            items.push(
                div()
                    .h(px(1.))
                    .mx(px(8.))
                    .my(px(4.))
                    .bg(th.line)
                    .into_any_element(),
            );
        };
        menu_items.push(make_item("重命名", mix, sel_id_menu.clone(), cx));
        mix += 1;
        if !sel_archived {
            let pin_label: &'static str = if pinned_sel { "取消置顶" } else { "置顶" };
            menu_items.push(make_item(pin_label, mix, sel_id_menu.clone(), cx));
            mix += 1;
        }
        menu_items.push(make_item("分叉会话", mix, sel_id_menu.clone(), cx));
        mix += 1;
        push_sep(&mut menu_items);
        menu_items.push(make_item("复制全部对话为 Markdown", mix, sel_id_menu.clone(), cx));
        mix += 1;
        menu_items.push(make_item("仅复制最终总结", mix, sel_id_menu.clone(), cx));
        mix += 1;
        menu_items.push(make_item("复制 Session ID", mix, sel_id_menu.clone(), cx));
        mix += 1;
        menu_items.push(make_item("复制 Session 链接", mix, sel_id_menu.clone(), cx));
        mix += 1;
        menu_items.push(make_item("导出会话", mix, sel_id_menu.clone(), cx));
        mix += 1;
        if !sel_archived {
            menu_items.push(make_item("移动到工作树…", mix, sel_id_menu.clone(), cx));
            mix += 1;
        }
        if !sel_archived {
            menu_items.push(make_item("重新加载会话", mix, sel_id_menu.clone(), cx));
            mix += 1;
        }
        if !sel_archived || !self.sidebar_collapsed {
            push_sep(&mut menu_items);
        }
        if sel_archived && !self.sidebar_collapsed {
            menu_items.push(make_item("恢复进行中", mix, sel_id_menu.clone(), cx));
            mix += 1;
        }
        if !sel_archived {
            // ChatHeader.vue: archive label is markSessionDone when sidebar tabs are
            // shown (sidebar expanded here), else archiveSession. Copy-link item
            // (sessionLinkCopyable capability) has no GPUI capability source and
            // stays omitted until that capability bit exists.
            let archive_label: &'static str = if self.sidebar_collapsed {
                "归档会话"
            } else {
                "标记为完成"
            };
            menu_items.push(make_item(archive_label, mix, sel_id_menu.clone(), cx));
            mix += 1;
        }
        push_sep(&mut menu_items);
        menu_items.push(make_item("删除会话…", mix, sel_id_menu.clone(), cx));
        if self.move_for.as_deref() == Some(sel_id_menu.as_str()) && !self.worktrees.is_empty() {
            push_sep(&mut menu_items);
            for (wix, wt) in self.worktrees.clone().iter().enumerate() {
                if wt.current {
                    continue;
                }
                let move_sid = sel_id_menu.clone();
                let move_path = wt.path.clone();
                menu_items.push(
                    div()
                        .id(("move-wt-item", wix))
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(th.text)
                                .child(tr_fmt(self.locale(), "移动到 {}", &[(wt.branch).to_string()])),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let _ = this.cmd_tx.send(UiCmd::MoveSession(
                                    move_sid.clone(),
                                    move_path.clone(),
                                ));
                                this.move_for = None;
                                this.show_session_menu = false;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
        }
        let session_menu_card: AnyElement = div()
            .id("session-menu")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _ev, _w, cx| {
                    cx.stop_propagation();
                }),
            )
            .absolute()
            .top(px(PANEL_HEAD_H))
            .left(px(16.))
            .w(px(224.))
            .rounded(px(12.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(th.line)
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.08),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(-6.0),
                inset: false,
            }])
            .flex()
            .flex_col()
            .py(px(4.))
            .children(menu_items)
            .into_any_element();
        session_menu_card
    }
}

pub trait SidebarHost {
    fn sidebar_tabs_enabled(&self) -> bool;
    fn load_all_sessions(&mut self);
    fn ensure_done_sessions(&mut self);
    fn emit_select_session(&mut self, session_id: &str, source: &str);
    fn emit_create_in_workspace(&mut self, workspace_id: &str);
    fn emit_add_workspace_paths(&mut self, paths: &[String]);
    fn locate_session(&mut self, session_id: &str);
    fn locate_workspace(&mut self, workspace_id: &str);
    fn expand_group_if_collapsed(&mut self, ws_id: Option<&str>, session_id: Option<&str>);
    fn reveal_pinned_section(&mut self);
    fn sibling_order(&self) -> Vec<String>;
    fn group_of_session(&self, session_id: &str) -> Option<String>;
    fn open_directory_in_native(&mut self, path: &str) -> bool;
    fn notify_warning(&mut self, key: &str);
    fn track_action_invoked(&mut self, action: &str, source: &str);
    fn switch_dev_backend(&mut self, name: &str) -> bool;
    fn reload_window(&mut self);
    fn can_drop_folders(&self) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopSidebarHost {
    pub tabs_enabled: bool,
    pub drop_enabled: bool,
    pub selected_session: Option<(String, String)>,
    pub warnings: Vec<String>,
    pub reload_calls: u64,
}

impl SidebarHost for DesktopSidebarHost {
    fn sidebar_tabs_enabled(&self) -> bool { self.tabs_enabled }
    fn load_all_sessions(&mut self) {}
    fn ensure_done_sessions(&mut self) {}
    fn emit_select_session(&mut self, session_id: &str, source: &str) {
        self.selected_session = Some((session_id.to_string(), source.to_string()));
    }
    fn emit_create_in_workspace(&mut self, _workspace_id: &str) {}
    fn emit_add_workspace_paths(&mut self, _paths: &[String]) {}
    fn locate_session(&mut self, _session_id: &str) {}
    fn locate_workspace(&mut self, _workspace_id: &str) {}
    fn expand_group_if_collapsed(&mut self, _ws_id: Option<&str>, _session_id: Option<&str>) {}
    fn reveal_pinned_section(&mut self) {}
    fn sibling_order(&self) -> Vec<String> { Vec::new() }
    fn group_of_session(&self, _session_id: &str) -> Option<String> { None }
    fn open_directory_in_native(&mut self, _path: &str) -> bool { false }
    fn notify_warning(&mut self, key: &str) {
        self.warnings.push(key.to_string());
    }
    fn track_action_invoked(&mut self, action: &str, source: &str) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            "sidebar_action",
            json!({ "action": action, "source": source }),
        );
    }
    fn switch_dev_backend(&mut self, _name: &str) -> bool { false }
    fn reload_window(&mut self) { self.reload_calls += 1; }
    fn can_drop_folders(&self) -> bool { self.drop_enabled }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarController {
    pub show_search: bool,
    pub status_tab: String,
    pub dev_backend_current: String,
    pub dev_backend_presets: std::collections::BTreeMap<String, String>,
    pub folder_drop_depth: usize,
    pub folder_drop_active: bool,
    pub backend_menu_open: bool,
    pub logo_blinking: bool,
}

impl SidebarController {
    pub fn preset_url(&self, name: &str) -> String {
        self.dev_backend_presets.get(name).cloned().unwrap_or_default()
    }

    pub fn is_current_backend(&self, name: &str) -> bool {
        self.dev_backend_presets
            .get(name)
            .is_some_and(|p| !p.is_empty() && p == &self.dev_backend_current)
    }

    pub fn open_search(&mut self, host: &mut dyn SidebarHost) {
        host.load_all_sessions();
        self.show_search = true;
    }

    pub fn toggle_search(&mut self, host: &mut dyn SidebarHost) {
        if self.show_search {
            self.show_search = false;
        } else {
            self.open_search(host);
        }
    }

    pub fn on_search_button_click(&mut self, host: &mut dyn SidebarHost) {
        host.track_action_invoked("searchSessions", "button");
        self.open_search(host);
    }

    pub fn on_search_select_session(&mut self, host: &mut dyn SidebarHost, session_id: &str) {
        host.emit_select_session(session_id, "search");
        host.locate_session(session_id);
    }

    pub fn on_search_select_workspace(&mut self, host: &mut dyn SidebarHost, workspace_id: &str) {
        host.locate_workspace(workspace_id);
    }

    pub fn set_status_tab(&mut self, host: &mut dyn SidebarHost, tab: &str) {
        if !host.sidebar_tabs_enabled() {
            return;
        }
        if matches!(tab, "open" | "done" | "workspaces") {
            self.status_tab = tab.to_string();
            if tab == "done" {
                host.ensure_done_sessions();
            }
        }
    }

    pub fn select_sibling(
        &mut self,
        host: &mut dyn SidebarHost,
        delta: isize,
        active_workspace_id: &str,
        active_session_id: &str,
    ) {
        let ids = host.sibling_order();
        if ids.is_empty() {
            return;
        }
        let current = if self.status_tab == "workspaces" {
            active_workspace_id
        } else {
            active_session_id
        };
        let len = ids.len() as isize;
        let idx = ids.iter().position(|id| id == current);
        let next_idx = match idx {
            None => if delta > 0 { 0 } else { ids.len() - 1 },
            Some(i) => ((i as isize + delta).rem_euclid(len)) as usize,
        };
        let Some(id) = ids.get(next_idx).cloned() else {
            return;
        };
        if self.status_tab == "workspaces" {
            host.expand_group_if_collapsed(None, None);
            host.emit_create_in_workspace(&id);
            return;
        }
        let ws_id = host.group_of_session(&id);
        host.expand_group_if_collapsed(ws_id.as_deref(), Some(&id));
        host.emit_select_session(&id, "sidebar");
    }

    pub fn on_select_session(&self, host: &mut dyn SidebarHost, session_id: &str) {
        host.emit_select_session(session_id, "sidebar");
    }

    pub fn on_open_workspace_directory(&self, host: &mut dyn SidebarHost, path: &str) {
        if !host.open_directory_in_native(path) {
            host.notify_warning("sidebar.openDirectoryFailed");
        }
    }

    pub fn reveal_pinned_section(&self, host: &mut dyn SidebarHost) {
        host.reveal_pinned_section();
    }

    pub fn folder_drop_reset(&mut self) {
        self.folder_drop_depth = 0;
        self.folder_drop_active = false;
    }

    pub fn on_folder_drag_enter(&mut self, host: &dyn SidebarHost, is_folder_drag: bool) -> bool {
        if !host.can_drop_folders() || !is_folder_drag {
            return false;
        }
        self.folder_drop_depth += 1;
        self.folder_drop_active = true;
        true
    }

    pub fn on_folder_drag_over(&self, host: &dyn SidebarHost, is_folder_drag: bool) -> bool {
        host.can_drop_folders() && is_folder_drag
    }

    pub fn on_folder_drag_leave(&mut self, host: &dyn SidebarHost, is_folder_drag: bool) {
        if !host.can_drop_folders() || !is_folder_drag {
            return;
        }
        self.folder_drop_depth = self.folder_drop_depth.saturating_sub(1);
        if self.folder_drop_depth == 0 {
            self.folder_drop_active = false;
        }
    }

    pub fn on_folder_drop(&mut self, host: &mut dyn SidebarHost, paths: &[String]) {
        self.folder_drop_reset();
        if !host.can_drop_folders() || paths.is_empty() {
            return;
        }
        host.emit_add_workspace_paths(paths);
    }

    pub fn toggle_backend_menu(&mut self) {
        if self.dev_backend_presets.is_empty() {
            return;
        }
        self.backend_menu_open = !self.backend_menu_open;
    }

    pub fn choose_backend(&mut self, host: &mut dyn SidebarHost, name: &str) {
        if self.is_current_backend(name) {
            self.backend_menu_open = false;
            return;
        }
        if !host.switch_dev_backend(name) {
            self.backend_menu_open = false;
            return;
        }
        host.reload_window();
    }

    pub fn blink_once(&mut self) {
        self.logo_blinking = true;
    }

    pub fn on_logo_click(&mut self) {
        self.blink_once();
    }
}
