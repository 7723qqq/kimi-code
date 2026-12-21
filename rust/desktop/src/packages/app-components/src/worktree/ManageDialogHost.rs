//! Desktop methods ported from worktree/ManageDialogHost.rs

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

    pub fn wt_branches_info(&self) -> Option<&Value> {
        if self.wt_branches_root.is_empty() {
            return None;
        }
        self.wt_branches.as_ref()
    }

    pub fn wt_availability(&self) -> &'static str {
        let Some(info) = self.wt_branches_info() else {
            return "loading";
        };
        if info.get("error").is_some() {
            return "failed";
        }
        if info.get("is_repo").and_then(Value::as_bool) != Some(true) {
            return "notGitRepo";
        }
        if self.wt_resolve_branch(info).is_none() {
            return "failed";
        }
        "available"
    }

    pub fn wt_resolve_branch(&self, info: &Value) -> Option<String> {
        let branches: Vec<String> = info
            .get("branches")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| b.get("name").and_then(Value::as_str).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(pick) = &self.wt_branch_pick {
            if branches.contains(pick) {
                return Some(pick.clone());
            }
        }
        let head = info.get("head_branch").and_then(Value::as_str).unwrap_or("");
        if !head.is_empty() && branches.iter().any(|b| b == head) {
            return Some(head.to_string());
        }
        branches.into_iter().next()
    }

    pub fn wt_can_include(&self, branch: &str) -> bool {
        let Some(info) = self.wt_branches_info() else {
            return false;
        };
        info.get("dirty").and_then(Value::as_bool).unwrap_or(false)
            && info.get("head_branch").and_then(Value::as_str) == Some(branch)
    }

    pub fn wt_selected_remote_ref(&self, branch: &str) -> Option<String> {
        let info = self.wt_branches_info()?;
        info.get("branches")?
            .as_array()?
            .iter()
            .find(|b| b.get("name").and_then(Value::as_str) == Some(branch))
            .and_then(|b| b.get("remote_ref"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
    }

    pub fn wt_effective_worktree(&self) -> bool {
        self.wt_env_worktree && self.wt_availability() == "available"
    }

    pub fn new_session_worktree_request(&self) -> Option<(String, bool, bool)> {
        self.new_session_worktree_request_for(&workspace_root())
    }

    pub fn new_session_worktree_request_for(&self, root: &str) -> Option<(String, bool, bool)> {
        if !self.wt_effective_worktree() || self.wt_branches_root != root {
            return None;
        }
        let info = self.wt_branches_info()?;
        let branch = self.wt_resolve_branch(info)?;
        let include_local = self.wt_include_local && self.wt_can_include(&branch);
        let use_remote = self.wt_use_remote
            && self.wt_selected_remote_ref(&branch).is_some();
        Some((branch, include_local, use_remote))
    }

    pub fn wt_persist_prefs(&self, root: &str) {
        let Some(branch) = self.wt_branch_pick.clone() else {
            return;
        };
        let path = kimi_home().join("desktop-prefs.json");
        let mut prefs = read_local_json_for_init();
        if !prefs.is_object() {
            prefs = json!({});
        }
        let source = if self.wt_include_local {
            json!({ "branch": branch, "includeLocalChanges": true })
        } else {
            json!({ "branch": branch })
        };
        if let Some(map) = prefs.get_mut("worktreeSourceByRoot").and_then(Value::as_object_mut) {
            map.insert(root.to_string(), source);
        } else {
            prefs.as_object_mut().unwrap().insert(
                "worktreeSourceByRoot".to_string(),
                json!({ root: source }),
            );
        }
        if let Some(map) = prefs.get_mut("worktreeUseRemoteByRoot").and_then(Value::as_object_mut) {
            map.insert(root.to_string(), json!(self.wt_use_remote));
        } else {
            prefs.as_object_mut().unwrap().insert(
                "worktreeUseRemoteByRoot".to_string(),
                json!({ root: self.wt_use_remote }),
            );
        }
        let _ = write_json_atomic(&path, &prefs);
    }

    pub fn selected_worktree_value(&self) -> Option<Value> {
        let sid = self.selected.as_ref()?;
        self.sessions
            .iter()
            .find(|s| &s.id == sid)
            .and_then(|s| s.worktree.clone())
    }

    pub fn wt_run_card_action(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "viewOutput" {
            self.wt_card_output_open = !self.wt_card_output_open;
            cx.notify();
            return;
        }
        if id == "manage" {
            self.panel_open = true;
            self.panel_page = PanelPage::Settings;
            self.settings_section = "workspaces".to_string();
            self.settings_error = None;
            cx.notify();
            return;
        }
        if self.wt_card_busy.is_some() {
            return;
        }
        let Some(sid) = self.selected.clone() else {
            return;
        };
        let (segment, body): (&str, Value) = match id {
            "retry" => ("retry", json!({})),
            "createFromLocal" => ("retry", json!({ "use_remote": false })),
            "createFromRemote" => (
                "retry",
                json!({ "use_remote": true, "include_local_changes": false }),
            ),
            "useLocal" => ("use_local", json!({})),
            "recreate" => ("recreate", json!({})),
            "stop" => ("cancel", json!({})),
            _ => return,
        };
        self.wt_card_busy = Some(id.to_string());
        let _ = self.cmd_tx.send(UiCmd::SessionWorktreeAction(
            sid,
            segment.to_string(),
            body,
        ));
        cx.notify();
    }

    pub fn wt_progress_block_el(
        &mut self,
        th: Theme,
        wt: &Value,
        session_id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(view) = wt_block_view(wt, self.locale()) else {
            return div().into_any_element();
        };
        let purpose = wt
            .get("setup")
            .and_then(|s| s.get("purpose"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let status = wt
            .get("setup")
            .and_then(|s| s.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let state_key = format!("{session_id}:{purpose}:{status}");
        if self.wt_block_key != state_key {
            self.wt_block_key = state_key;
            self.wt_block_open = view.default_open;
        }
        let open = view.expandable && self.wt_block_open;
        let mut col = div().flex().flex_col().gap(px(4.));
        let mut header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(view.title.clone()),
            );
        if let Some(meta) = &view.meta {
            header = header.child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(meta.clone()),
            );
        }
        if view.expandable {
            header = header.child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(if open { "▾" } else { "▸" }),
            );
        }
        let expandable_now = view.expandable;
        let header = header.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _ev, _w, cx| {
                if expandable_now {
                    this.wt_block_open = !this.wt_block_open;
                }
                cx.notify();
            }),
        );
        col = col.child(header);
        if let Some(note) = &view.note {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(th.muted)
                    .child(note.clone()),
            );
        }
        if open {
            for step in &view.steps {
                let (glyph, glyph_color) = match step.tone.as_str() {
                    "done" => ("✓", th.success),
                    "failed" => ("⚠", th.danger),
                    "running" => ("◌", th.muted),
                    "stopped" => ("⊘", th.muted),
                    "skipped" => ("○", th.faint),
                    _ => ("○", th.faint),
                };
                let mut body = div().flex().flex_col().gap(px(1.)).flex_1().min_w_0();
                body = body.child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(th.text)
                        .child(step.label.clone()),
                );
                if let Some(command) = &step.command {
                    body = body.child(
                        div()
                            .text_size(px(12.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(command.clone()),
                    );
                }
                if step.tone != "done" {
                    if let Some(output) = &step.output {
                        for line in output.lines() {
                            body = body.child(
                                div()
                                    .text_size(px(11.))
                                    .font_family(code_font_name())
                                    .text_color(th.faint)
                                    .child(line.to_string()),
                            );
                        }
                    }
                }
                col = col.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.))
                        .py(px(2.))
                        .child(
                            div()
                                .w(px(16.))
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(glyph_color)
                                .child(glyph),
                        )
                        .child(body),
                );
            }
        }
        div()
            .w_full()
            .max_w(px(READ_COL_W))
            .mt(px(12.))
            .rounded(px(12.))
            .border(px(0.5))
            .border_color(th.line)
            .bg(th.surface)
            .px(px(16.))
            .py(px(12.))
            .child(col)
            .into_any_element()
    }

    pub fn wt_card_el(&mut self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.pending.is_some() {
            return None;
        }
        let wt = self.selected_worktree_value()?;
        let view = wt_card_view(&wt, self.locale())?;
        if self.wt_card_key != view.key {
            self.wt_card_key = view.key.clone();
            self.wt_card_output_open = false;
        }
        let busy = self.wt_card_busy.clone();
        let output_open = self.wt_card_output_open;
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(if view.spin { "◌" } else { "○" }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(view.title.clone()),
                ),
        );
        if let Some(body) = &view.body {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(th.text)
                    .child(body.clone()),
            );
        }
        if let Some(command) = &view.command {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .font_family(code_font_name())
                    .text_color(th.muted)
                    .child(command.clone()),
            );
        }
        if !view.files.is_empty() {
            let mut files_col = div().flex().flex_col().gap(px(1.));
            for file in view.files.iter().take(50) {
                files_col = files_col.child(
                    div()
                        .text_size(px(12.))
                        .font_family(code_font_name())
                        .text_color(th.muted)
                        .child(file.clone()),
                );
            }
            col = col.child(
                div()
                    .id("wt-card-files")
                    .max_h(px(120.))
                    .overflow_y_scroll()
                    .rounded(px(6.))
                    .bg(th.well)
                    .px(px(8.))
                    .py(px(6.))
                    .child(files_col),
            );
        }
        if output_open {
            if let Some(output) = &view.output {
                let mut out_col = div().flex().flex_col().gap(px(1.));
                for line in output.lines() {
                    out_col = out_col.child(
                        div()
                            .text_size(px(11.))
                            .font_family(code_font_name())
                            .text_color(th.muted)
                            .child(line.to_string()),
                    );
                }
                col = col.child(
                    div()
                        .rounded(px(6.))
                        .bg(th.well)
                        .px(px(8.))
                        .py(px(6.))
                        .child(out_col),
                );
            }
        }
        let mut row = div().flex().flex_row().items_center().gap(px(8.));
        for (aix, action) in view.actions.iter().enumerate() {
            let aid = action.id.clone();
            let label = if action.id == "viewOutput" && output_open {
                t(self.locale(), "wt.action_hide_output").to_string()
            } else {
                action.label.clone()
            };
            let disabled = busy.is_some() && busy.as_deref() != Some(action.id.as_str());
            let primary = action.primary;
            let btn = div()
                .id(("wt-card-action", aix))
                .flex_none()
                .px(px(10.))
                .py(px(5.))
                .rounded(px(6.))
                .when(!disabled, |d| d.cursor_pointer())
                .border(px(0.5))
                .text_size(px(13.))
                .line_height(px(18.))
                .when(primary, |d| {
                    d.bg(th.accent)
                        .border_color(th.accent)
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                })
                .when(!primary, |d| {
                    d.border_color(th.line).text_color(th.text).hover(|d| d.bg(th.hover))
                })
                .when(disabled, |d| d.opacity(0.45))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        if disabled {
                            return;
                        }
                        this.wt_run_card_action(&aid, cx);
                    }),
                );
            row = row.child(btn);
        }
        col = col.child(row);
        Some(
            div()
                .w_full()
                .rounded(px(10.))
                .border(px(0.5))
                .border_color(th.line)
                .bg(th.surface)
                .px(px(12.))
                .py(px(10.))
                .child(col)
                .into_any_element(),
        )
    }
}
