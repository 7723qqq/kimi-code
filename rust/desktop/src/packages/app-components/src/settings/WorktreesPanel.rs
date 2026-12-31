//! Desktop methods ported from settings/WorktreesPanel.rs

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

pub fn parse_worktree_listing(data: &Value) -> (Vec<WorktreeRow>, (String, String, String)) {
    let repo_root = data
        .get("repo_root")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let current_root = data
        .get("current_checkout_root")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let repo_branch = data
        .get("repo_branch")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let rows = data
        .get("worktrees")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|w| {
                    let path = w.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                    let current = !current_root.is_empty() && path == current_root;
                    WorktreeRow {
                        path,
                        name: w.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                        head: w.get("head").and_then(Value::as_str).unwrap_or("").to_string(),
                        branch: w
                            .get("branch")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        current,
                        missing: w
                            .get("missing")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        managed: w
                            .get("managed")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    }
                })
                .filter(|w| !w.path.is_empty())
                .collect()
        })
        .unwrap_or_default();
    (rows, (repo_root, current_root, repo_branch))
}

pub fn worktree_size_text(bytes: i64) -> String {
    if bytes < 0 {
        return String::new();
    }
    const MB: i64 = 1024 * 1024;
    const GB: i64 = 1024 * MB;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", (bytes as f64 / MB as f64).round() as i64)
    }
}

    pub fn settings_worktrees_manage(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let mut col = div().flex().flex_col().gap_2();
        if let Some(prompt) = crate::packages::app_client::src::composables::worktreeProjectPrompt::current_worktree_project_prompt() {
            col = col.child(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.accent)
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(prompt.project),
            );
        }
        let list = data.get("list").cloned().unwrap_or(Value::Null);
        let items = Self::settings_array(&list, &["items"]);
        let total_bytes = list.get("total_size_bytes").and_then(Value::as_i64).unwrap_or(0);
        col = col.child(div().text_size(px(13.)).text_color(th.text).child(self.tr("tab.worktrees")));
        if total_bytes > 0 {
            let reminder = total_bytes >= 5 * 1024 * 1024 * 1024;
            let label = if reminder {
                tr_fmt_named(
                    self.locale(),
                    "磁盘占用提醒: {size}",
                    &[("size", Self::worktree_size_text(total_bytes))],
                )
            } else {
                tr_fmt_named(
                    self.locale(),
                    "总大小: {size}",
                    &[("size", Self::worktree_size_text(total_bytes))],
                )
            };
            col = col.child(
                div()
                    .text_size(px(11.))
                    .text_color(if reminder { th.warning } else { th.muted })
                    .child(label),
            );
        }
        // group by workspace preserving first-appearance order
        let mut groups: Vec<(String, String, Vec<Value>, i64)> = Vec::new();
        for entry in &items {
            let gkey = {
                let n = Self::settings_pick(entry, &["workspace_name"]);
                if !n.is_empty() {
                    n
                } else {
                    let idv = Self::settings_pick(entry, &["workspace_id"]);
                    if !idv.is_empty() {
                        idv
                    } else {
                        Self::settings_pick(entry, &["repo_root", "path"])
                    }
                }
            };
            let gname = {
                let n = Self::settings_pick(entry, &["workspace_name"]);
                if !n.is_empty() {
                    n.clone()
                } else {
                    gkey.clone()
                }
            };
            let size_b = entry.get("size_bytes").and_then(Value::as_i64).unwrap_or(0);
            match groups.iter_mut().find(|(k, _, _, _)| *k == gkey) {
                Some((_, _, rows, total)) => {
                    rows.push(entry.clone());
                    *total += size_b;
                }
                None => groups.push((gkey, gname, vec![entry.clone()], size_b)),
            }
        }
        let any_deletable = items.iter().any(|e| {
            let sessions = e
                .get("sessions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            !sessions
                .iter()
                .any(|s| s.get("busy").and_then(Value::as_bool) == Some(true))
        });
        {
            let mut actions = div().flex().gap_1().items_center();
            if self.wt_batch_mode {
                let n_selected = self.wt_selected.len();
                actions = actions.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.muted)
                        .child(tr_fmt_named(
                            self.locale(),
                            "已选 {n} 个",
                            &[("n", n_selected.to_string())],
                        )),
                );
                let btn_cancel_batch =
                    self.settings_btn("wt-batch-cancel", "取消批量", th, cx, |this, cx| {
                        this.wt_batch_mode = false;
                        this.wt_selected.clear();
                        cx.notify();
                    });
                actions = actions.child(btn_cancel_batch);
                let btn_del_selected =
                    self.settings_btn("wt-batch-delete", "删除所选", th, cx, |this, cx| {
                        if this.wt_selected.is_empty() {
                            return;
                        }
                        let paths = this.wt_selected.clone();
                        this.wt_confirm_paths = paths.clone();
                        this.wt_m_inspect = None;
                        this.wt_m_delete_branch = false;
                        this.settings_act(
                            "worktrees",
                            "POST",
                            "/api/v1/worktrees:inspect".into(),
                            Some(json!({ "paths": paths })),
                            cx,
                        );
                    });
                actions = actions.child(btn_del_selected);
            } else {
                let btn_batch = self.settings_btn("wt-batch-enter", "批量删除", th, cx, |this, cx| {
                    this.wt_batch_mode = true;
                    cx.notify();
                });
                if any_deletable {
                    actions = actions.child(btn_batch);
                }
            }
            let btn_refresh = self.settings_btn("wt-refresh-sizes", "刷新大小", th, cx, |this, cx| {
                this.settings_act("worktrees", "GET", "/api/v1/worktrees?refresh=sizes".into(), None, cx);
            });
            actions = actions.child(btn_refresh);
            col = col.child(actions);
            let env_opts = vec![
                crate::packages::app_components::src::worktree::CreateEnvironmentPicker::EnvironmentOption {
                    id: "local".to_string(),
                    icon: "🗀".to_string(),
                    label: "Local".to_string(),
                    description: String::new(),
                    disabled: false,
                    loading: false,
                },
            ];
            let mut branch_rows: Vec<crate::packages::app_components::src::worktree::CreateSourceBranchPicker::BranchGroupRow> = Vec::new();
            let mut seen_branches: std::collections::HashSet<String> = std::collections::HashSet::new();
            for item in &items {
                let b = Self::settings_pick(item, &["branch", "head_branch"]);
                if !b.is_empty() && seen_branches.insert(b.clone()) {
                    let idx = branch_rows.len();
                    branch_rows.push(crate::packages::app_components::src::worktree::CreateSourceBranchPicker::BranchGroupRow {
                        row: crate::packages::app_components::src::worktree::CreateSourceBranchPicker::BranchRow {
                            key: b.clone(),
                            branch: b,
                            include_local_changes: false,
                            selected: idx == 0,
                            remote: None,
                        },
                        index: idx,
                    });
                }
            }
            let selected_branch = branch_rows
                .first()
                .map(|r| r.row.branch.clone())
                .unwrap_or_default();
            let branch_groups: Vec<crate::packages::app_components::src::worktree::CreateSourceBranchPicker::BranchGroup> =
                if branch_rows.is_empty() {
                    Vec::new()
                } else {
                    vec![crate::packages::app_components::src::worktree::CreateSourceBranchPicker::BranchGroup {
                        key: "local".to_string(),
                        label: "Local",
                        rows: branch_rows,
                    }]
                };
            col = col.child(
                crate::packages::app_components::src::worktree::CreatePicker::create_picker_el(
                    &self.tr("tab.worktrees"),
                    false,
                    th,
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                crate::packages::app_components::src::worktree::CreateEnvironmentPicker::create_environment_picker_el(
                                    &env_opts,
                                    "local",
                                    false,
                                    th,
                                ),
                            )
                            .child(
                                crate::packages::app_components::src::worktree::CreateSourceBranchPicker::create_source_branch_picker_el(
                                    &selected_branch,
                                    &branch_groups,
                                    false,
                                    th,
                                ),
                            )
                            .into_any_element(),
                    ),
                ),
            );
        }
        if !self.wt_confirm_paths.is_empty() {
            let inspect_items: Vec<Value> = self
                .wt_m_inspect
                .as_ref()
                .and_then(|v| v.get("items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut delete_items: Vec<crate::packages::app_components::src::worktree::manage_delete_list::ManageDeleteListItem> = Vec::new();
            for path in self.wt_confirm_paths.clone() {
                let base = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                let loss = inspect_items
                    .iter()
                    .find(|i| i.get("path").and_then(Value::as_str) == Some(path.as_str()))
                    .and_then(|risk| {
                        let un = risk.get("uncommitted_files").and_then(Value::as_i64).unwrap_or(0);
                        let up = risk.get("unpushed_commits").and_then(Value::as_i64).unwrap_or(0);
                        (un > 0 || up > 0).then(|| format!("未提交 {un} · 未推送 {up}"))
                    });
                delete_items.push(crate::packages::app_components::src::worktree::manage_delete_list::ManageDeleteListItem {
                    key: path.clone(),
                    name: base,
                    meta: path,
                    loss,
                    name_is_directory: true,
                    state: None,
                    state_text: None,
                });
            }
            let confirm_title = tr_fmt_named(
                self.locale(),
                "确认删除 {n} 个工作树?",
                &[("n", self.wt_confirm_paths.len().to_string())],
            );
            let del_branch = self.wt_m_delete_branch;
            let btn_branch = self.settings_btn(
                "wt-delete-branch",
                if del_branch { "删除分支: 开" } else { "删除分支: 关" },
                th,
                cx,
                move |this, cx| {
                    this.wt_m_delete_branch = !del_branch;
                    cx.notify();
                },
            );
            let btn_do_delete =
                self.settings_btn("wt-delete-confirm", "确认删除", th, cx, |this, cx| {
                    let paths = this.wt_confirm_paths.clone();
                    let del_branch = this.wt_m_delete_branch;
                    this.wt_confirm_paths.clear();
                    this.wt_m_inspect = None;
                    let _ = this.cmd_tx.send(UiCmd::WorktreeBatchRemove(paths, del_branch));
                    cx.notify();
                });
            let btn_cancel_delete =
                self.settings_btn("wt-delete-cancel", "取消", th, cx, |this, cx| {
                    this.wt_confirm_paths.clear();
                    this.wt_m_inspect = None;
                    cx.notify();
                });
            col = col.child(
                crate::apps::desktop::src::renderer::components::dialogs::WorktreeDialog::worktree_dialog_el(
                    &crate::apps::desktop::src::renderer::components::dialogs::WorktreeDialog::WorktreeDialogState {
                        props: crate::apps::desktop::src::renderer::components::dialogs::WorktreeDialog::Props {
                            open: true,
                            workspace: self.settings_data.get("workspaces").cloned().unwrap_or(Value::Null),
                            activeSessionId: self.selected.clone(),
                            sessionBusy: self.is_running,
                        },
                        name: String::new(),
                        base: String::new(),
                        branch: String::new(),
                        pending_removal: self.wt_m_inspect.clone(),
                        discard_all: self.wt_m_delete_branch,
                        force: false,
                        action_busy: false,
                        listing_current_checkout_root: None,
                        events: Vec::new(),
                    },
                ),
            );
            col = col.child(
                crate::packages::app_components::src::worktree::ManageDeleteDialog::manage_delete_dialog_el(
                    &confirm_title,
                    crate::packages::app_components::src::worktree::manage_delete_list::manage_delete_list_el(
                        &delete_items,
                        th,
                    )
                    .into_any_element(),
                    vec![
                        btn_branch.into_any_element(),
                        btn_do_delete.into_any_element(),
                        btn_cancel_delete.into_any_element(),
                    ],
                    th,
                )
                .border_color(th.danger),
            );
        }
        if items.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child("暂无工作树"),
            );
            return content.child(col);
        }
        for (gkey, gname, rows, gsize) in &groups {
            let collapsed = self.wt_collapsed.contains(gkey);
            let size_text = Self::worktree_size_text(*gsize);
            let summary = if size_text.is_empty() {
                tr_fmt_named(
                    self.locale(),
                    "{n} 个工作树",
                    &[("n", rows.len().to_string())],
                )
            } else {
                format!(
                    "{} · {}",
                    tr_fmt_named(
                        self.locale(),
                        "{n} 个工作树",
                        &[("n", rows.len().to_string())]
                    ),
                    size_text
                )
            };
            let mut head = div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(12.)).text_color(th.text).child(gname.clone()))
                .child(div().text_size(px(11.)).text_color(th.muted).child(summary));
            if self.wt_batch_mode {
                let deletable_in_group: Vec<String> = rows
                    .iter()
                    .filter(|e| {
                        let sessions = e
                            .get("sessions")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        !sessions
                            .iter()
                            .any(|s| s.get("busy").and_then(Value::as_bool) == Some(true))
                    })
                    .filter_map(|e| {
                        let pth = Self::settings_pick(e, &["path"]);
                        if pth.is_empty() { None } else { Some(pth) }
                    })
                    .collect();
                let all_sel = !deletable_in_group.is_empty()
                    && deletable_in_group.iter().all(|p| self.wt_selected.contains(p));
                let group_paths = deletable_in_group.clone();
                let btn_gsel = self.settings_btn(
                    "wt-group-select",
                    if all_sel { "取消全选" } else { "全选本项目" },
                    th,
                    cx,
                    move |this, cx| {
                        let all = !group_paths.is_empty()
                            && group_paths.iter().all(|p| this.wt_selected.contains(p));
                        if all {
                            this.wt_selected.retain(|p| !group_paths.contains(p));
                        } else {
                            for pth in &group_paths {
                                if !this.wt_selected.contains(pth) {
                                    this.wt_selected.push(pth.clone());
                                }
                            }
                        }
                        cx.notify();
                    },
                );
                head = head.child(btn_gsel);
            }
            let gkey_c = gkey.clone();
            let btn_collapse = self.settings_btn(
                "wt-group-collapse",
                if collapsed { "展开" } else { "收起" },
                th,
                cx,
                move |this, cx| {
                    if let Some(pos) = this.wt_collapsed.iter().position(|k| k == &gkey_c) {
                        this.wt_collapsed.remove(pos);
                    } else {
                        this.wt_collapsed.push(gkey_c.clone());
                    }
                    cx.notify();
                },
            );
            head = head.child(btn_collapse);
            col = col.child(head);
            if collapsed {
                continue;
            }
            for entry in rows {
                let path = Self::settings_pick(entry, &["path"]);
                let sessions = entry
                    .get("sessions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let primary = sessions
                    .iter()
                    .find(|s| s.get("archived").and_then(Value::as_bool) != Some(true))
                    .or_else(|| sessions.first());
                let busy = sessions
                    .iter()
                    .any(|s| s.get("busy").and_then(Value::as_bool) == Some(true));
                let deletable = !busy;
                let title = primary
                    .and_then(|s| s.get("title").and_then(Value::as_str))
                    .filter(|t| !t.is_empty())
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| Self::settings_pick(entry, &["name", "path"]));
                let is_archived = primary
                    .and_then(|s| s.get("archived").and_then(Value::as_bool))
                    .unwrap_or(false);
                let open_id = primary
                    .filter(|s| s.get("archived").and_then(Value::as_bool) != Some(true))
                    .and_then(|s| s.get("id").and_then(Value::as_str))
                    .unwrap_or("")
                    .to_string();
                let branch = Self::settings_pick(entry, &["branch"]);
                let size_b = entry.get("size_bytes").and_then(Value::as_i64).unwrap_or(0);
                let mut details: Vec<String> = Vec::new();
                let st = Self::worktree_size_text(size_b);
                if sessions.is_empty() {
                    details.push("无关联会话".to_string());
                } else if sessions.len() > 1 {
                    details.push(tr_fmt_named(
                        self.locale(),
                        "{n} 个会话使用中",
                        &[("n", sessions.len().to_string())],
                    ));
                }
                if busy {
                    details.push("会话运行中".to_string());
                }
                let failed_msg = self
                    .wt_failed
                    .iter()
                    .find(|(p, _)| *p == path)
                    .map(|(_, m)| m.clone());
                let mut row = div().flex().items_center().gap_2().px(px(10.));
                let is_sel = self.wt_batch_mode && self.wt_selected.contains(&path);
                if self.wt_batch_mode {
                    let sel_path = path.clone();
                    let btn_sel = self.settings_btn(
                        "wt-row-select",
                        if busy {
                            "运行中"
                        } else if is_sel {
                            "已选"
                        } else {
                            "选择"
                        },
                        th,
                        cx,
                        move |this, cx| {
                            if busy {
                                return;
                            }
                            if let Some(pos) = this.wt_selected.iter().position(|p| p == &sel_path) {
                                this.wt_selected.remove(pos);
                            } else {
                                this.wt_selected.push(sel_path.clone());
                            }
                            cx.notify();
                        },
                    );
                    row = row.child(btn_sel);
                }
                let mut note_parts: Vec<String> = Vec::new();
                if is_archived {
                    note_parts.push("已归档".to_string());
                }
                if !branch.is_empty() {
                    note_parts.push(branch.clone());
                }
                note_parts.extend(details.into_iter().filter(|d| *d != st));
                let note_line = note_parts.join(" · ");
                row = row.child(
                    crate::packages::app_components::src::worktree::ManageWorktreeRow::manage_worktree_row_el(
                        &title,
                        &st,
                        &note_line,
                        is_sel,
                        th,
                        None,
                    )
                    .flex_1()
                    .min_w_0(),
                );
                if let Some(fmsg) = &failed_msg {
                    row = row.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.danger)
                            .child(tr_fmt_named(
                                self.locale(),
                                "删除失败: {msg}",
                                &[("msg", fmsg.clone())],
                            )),
                    );
                }
                if !open_id.is_empty() {
                    let oid = open_id.clone();
                    let btn_open = self.settings_btn("wt-open-session", "打开会话", th, cx, move |this, cx| {
                        this.open_session(oid.clone(), cx);
                        this.panel_open = false;
                        cx.notify();
                    });
                    row = row.child(btn_open);
                }
                if !self.wt_batch_mode && deletable && !path.is_empty() {
                    let del_path = path.clone();
                    let btn_del = self.settings_btn("wt-row-delete", "删除", th, cx, move |this, cx| {
                        let paths = vec![del_path.clone()];
                        this.wt_confirm_paths = paths.clone();
                        this.wt_m_inspect = None;
                        this.wt_m_delete_branch = false;
                        this.settings_act(
                            "worktrees",
                            "POST",
                            "/api/v1/worktrees:inspect".into(),
                            Some(json!({ "paths": paths })),
                            cx,
                        );
                    });
                    row = row.child(btn_del);
                }
                col = col.child(row);
            }
        }
        content.child(col)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreePanelState {
    pub collapsed: std::collections::HashSet<String>,
    pub batch_mode: bool,
    pub selected: std::collections::HashSet<String>,
    pub output_path: Option<String>,
    pub refreshing_sizes: bool,
    pub delete_request_pending: bool,
    pub manage_view_tracked: bool,
}

pub fn toggle_in(set: &mut std::collections::HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_string());
    }
}

pub fn is_expanded(state: &WorktreePanelState, key: &str) -> bool {
    !state.collapsed.contains(key)
}

pub fn group_selected(state: &WorktreePanelState, deletable: &[String]) -> bool {
    !deletable.is_empty() && deletable.iter().all(|p| state.selected.contains(p))
}

pub fn toggle_group_selection(state: &mut WorktreePanelState, deletable: &[String]) {
    let select = !group_selected(state, deletable);
    for path in deletable {
        if select {
            state.selected.insert(path.clone());
        } else {
            state.selected.remove(path);
        }
    }
}

pub fn exit_batch(state: &mut WorktreePanelState) {
    state.batch_mode = false;
    state.selected.clear();
}

pub fn request_delete(state: &WorktreePanelState, paths: &[String]) -> bool {
    !paths.is_empty() && !state.delete_request_pending
}

pub fn toggle_output(state: &mut WorktreePanelState, path: &str) {
    if state.output_path.as_deref() == Some(path) {
        state.output_path = None;
    } else {
        state.output_path = Some(path.to_string());
    }
}

pub fn refresh(state: &mut WorktreePanelState) -> bool {
    if state.refreshing_sizes {
        return false;
    }
    state.refreshing_sizes = true;
    true
}

pub fn track_manage_viewed(
    state: &mut WorktreePanelState,
    mount_settled: bool,
    loaded: bool,
    total_size_bytes: Option<u64>,
    project_count: usize,
    worktree_count: usize,
    reminder_shown: bool,
) -> Option<Value> {
    let total = total_size_bytes?;
    if state.manage_view_tracked || !mount_settled || !loaded {
        return None;
    }
    state.manage_view_tracked = true;
    let mb: u64 = 1024 * 1024;
    let gb: u64 = 1024 * mb;
    let bucket = if total < 100 * mb {
        "<100mb"
    } else if total < gb {
        "100mb-1gb"
    } else if total < 5 * gb {
        "1-5gb"
    } else {
        "5gb+"
    };
    Some(json!({
        "project_count": project_count,
        "worktree_count": worktree_count,
        "total_size_bucket": bucket,
        "disk_reminder_shown": reminder_shown,
    }))
}
