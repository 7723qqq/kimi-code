//! Desktop methods ported from renderer/components/panel/panelAdapters.rs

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

    pub fn panel_changes_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let root = self.session_workspace_root();
        if self.changes_root != root && !self.changes_loading {
            self.changes_loading = true;
            self.changes_root = root.clone();
            match self.selected.clone() {
                Some(sid) if !sid.is_empty() => {
                    let _ = self.cmd_tx.send(UiCmd::RefreshGitStatus(sid, root.clone()));
                }
                _ => {
                    let _ = self.cmd_tx.send(UiCmd::RefreshChanges(root.clone()));
                }
            }
        }
        if self.operations_session != self.selected && self.selected.is_some() {
            self.operations_session = self.selected.clone();
            if let Some(sid) = self.selected.clone() {
                let _ = self.cmd_tx.send(UiCmd::RefreshOperations(sid));
            }
        }
        let ops_last = self
            .operations
            .last()
            .map(|o| {
                if o.description.is_empty() {
                    o.kind.clone()
                } else {
                    o.description.clone()
                }
            })
            .unwrap_or_else(|| "暂无操作记录".to_string());
        let op_records: Vec<crate::packages::app_core::src::api::types::AppOperationRecord> = self
            .operations
            .iter()
            .rev()
            .take(5)
            .map(|o| crate::packages::app_core::src::api::types::AppOperationRecord {
                id: o.id.clone(),
                kind: o.kind.clone(),
                description: o.description.clone(),
                ..Default::default()
            })
            .collect();
        let ops_list_el = (!op_records.is_empty()).then(|| {
            crate::packages::app_components::src::dialogs::OperationLogDialog::operation_log_dialog_el(
                &op_records,
                None,
                th,
            )
            .p(px(0.))
            .border(px(0.))
            .bg(rgba(0))
        });
        let ops_bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(12.))
            .py(px(8.))
            .bg(th.sidebar_bg)
            .border_t(px(1.))
            .border_color(th.line)
            .when_some(ops_list_el, |d, el| d.child(el))
            .child(div().text_size(px(12.)).text_color(th.muted).child("文件操作"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(ops_last),
            )
            .child(
                div()
                    .id("operation-undo")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child("撤销")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            if let Some(sid) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::OperationUndo(sid));
                            }
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("operation-redo")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(7.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child("重做")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            if let Some(sid) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::OperationRedo(sid));
                            }
                            cx.notify();
                        }),
                    ),
            );
        let rows = self.changes.clone();
        let selected_path = self.change_diff_path.clone();
        let mut list = div()
            .id("changes-list")
            .h(px(190.))
            .overflow_y_scroll()
            .track_scroll(&self.changes_scroll)
            .flex()
            .flex_col()
            .py(px(4.));
        if rows.is_empty() {
            let text = match &self.changes_error {
                Some(e) => e.clone(),
                None => {
                    if self.changes_loading {
                        "加载中…".to_string()
                    } else if self.git_branch.is_empty() && self.selected.is_none() {
                        "不是 Git 仓库或无 Git 信息".to_string()
                    } else {
                        "无改动（工作区干净）".to_string()
                    }
                }
            };
            list = list.child(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(text),
            );
        }
        if self.changes_tree_mode {
            let mut dir_order: Vec<String> = Vec::new();
            let mut by_dir: std::collections::BTreeMap<String, Vec<&ChangeRow>> =
                std::collections::BTreeMap::new();
            for row in &rows {
                let dir = match row.path.find('/') {
                    Some(idx) => row.path[..idx].to_string(),
                    None => String::new(),
                };
                if !by_dir.contains_key(&dir) {
                    dir_order.push(dir.clone());
                }
                by_dir.entry(dir).or_default().push(row);
            }
            dir_order.sort();
            if by_dir.contains_key("") {
                if let Some(pos) = dir_order.iter().position(|d| d.is_empty()) {
                    let root_dir = dir_order.remove(pos);
                    dir_order.insert(0, root_dir);
                }
            }
            for dir in &dir_order {
                let items = by_dir.get(dir).cloned().unwrap_or_default();
                let collapsed = self.changes_collapsed_dirs.contains(dir.as_str());
                if !dir.is_empty() {
                    let dir_key = dir.clone();
                    list = list.child(
                        div()
                            .id("change-tree-dir")
                            .mx(px(6.))
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(7.))
                            .flex()
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(if collapsed { "›" } else { "⌄" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(format!("{dir}/")),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(th.faint)
                                    .child(items.len().to_string()),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    if this.changes_collapsed_dirs.contains(&dir_key) {
                                        this.changes_collapsed_dirs.remove(&dir_key);
                                    } else {
                                        this.changes_collapsed_dirs.insert(dir_key.clone());
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                }
                if !collapsed {
                    for row in items {
                        let path = row.path.clone();
                        let active = path == selected_path;
                        let normalized = match row.status.as_str() {
                            "M" => "modified",
                            "A" => "added",
                            "D" => "deleted",
                            "R" => "renamed",
                            "C" => "conflicted",
                            "!" => "ignored",
                            other => other,
                        };
                        let kind = crate::packages::app_components::src::chat::DiffView::badge_kind(normalized);
                        let glyph = crate::packages::app_components::src::chat::DiffView::badge_glyph(normalized);
                        let gcolor: Hsla = match kind {
                            "modified" => th.warning,
                            "added" | "untracked" => th.success,
                            "deleted" | "conflicted" => th.danger,
                            "ignored" | "clean" => th.faint,
                            _ => th.muted,
                        };
                        list = list.child(
                            div()
                                .id("change-tree-row")
                                .mx(px(6.))
                                .px(px(10.))
                                .pl(px(26.))
                                .py(px(5.))
                                .rounded(px(7.))
                                .flex()
                                .gap_2()
                                .items_center()
                                .cursor_pointer()
                                .when(active, |d| d.bg(th.accent_soft))
                                .when(!active, |d| d.hover(|d| d.bg(th.hover)))
                                .child(
                                    div()
                                        .w(px(30.))
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(gcolor)
                                        .font_family(code_font_name())
                                        .child(glyph),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(if active { th.accent } else { th.text })
                                        .child(
                                            row.path
                                                .rsplit('/')
                                                .next()
                                                .unwrap_or(&row.path)
                                                .to_string(),
                                        ),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        let r = this.session_workspace_root();
                                        this.change_diff_path = path.clone();
                                        this.change_diff_loading = true;
                                        this.change_diff_text.clear();
                                        match this.selected.clone() {
                                            Some(sid) if !sid.is_empty() => {
                                                let _ = this.cmd_tx.send(UiCmd::FsDiff(sid, path.clone()));
                                            }
                                            _ => {
                                                let _ = this.cmd_tx.send(UiCmd::ChangeDiff(r, path.clone()));
                                            }
                                        }
                                        cx.notify();
                                    }),
                                ),
                        );
                    }
                }
            }
        } else {
        for (ix, row) in rows.iter().enumerate() {
            let path = row.path.clone();
            let normalized = match row.status.as_str() {
                "M" => "modified",
                "A" => "added",
                "D" => "deleted",
                "R" => "renamed",
                "C" => "conflicted",
                "!" => "ignored",
                other => other,
            };
            let kind = crate::packages::app_components::src::chat::DiffView::badge_kind(normalized);
            let glyph = crate::packages::app_components::src::chat::DiffView::badge_glyph(normalized);
            let gcolor: Hsla = match kind {
                "modified" => th.warning,
                "added" | "untracked" => th.success,
                "deleted" | "conflicted" => th.danger,
                "ignored" | "clean" => th.faint,
                _ => th.muted,
            };
            let active = path == selected_path;
            list = list.child(
                div()
                    .id(("change-row", ix))
                    .mx(px(6.))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .flex()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.accent_soft))
                    .when(!active, |d| d.hover(|d| d.bg(th.hover)))
                    .child(
                        div()
                            .w(px(30.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(gcolor)
                            .font_family(code_font_name())
                            .child(glyph),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(if active { th.accent } else { th.text })
                            .child(row.path.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let r = this.session_workspace_root();
                            this.change_diff_path = path.clone();
                            this.change_diff_loading = true;
                                this.change_diff_text.clear();
                            match this.selected.clone() {
                                Some(sid) if !sid.is_empty() => {
                                    let _ = this.cmd_tx.send(UiCmd::FsDiff(sid, path.clone()));
                                }
                                _ => {
                                    let _ = this.cmd_tx.send(UiCmd::ChangeDiff(r, path.clone()));
                                }
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        }
        let diff_title = if self.change_diff_path.is_empty() {
            "选择文件查看 diff".to_string()
        } else {
            self.change_diff_path.clone()
        };
        let mut turn_hist_el = div()
            .flex()
            .flex_col()
            .gap_1()
            .px(px(12.))
            .py(px(8.))
            .bg(th.sidebar_bg)
            .border_t(px(1.))
            .border_color(th.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_size(px(12.)).text_color(th.muted).child("回合文件变更"))
                    .child(
                        div()
                            .w(px(90.))
                            .rounded(px(8.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .px(px(6.))
                            .py(px(2.))
                            .child(
                                Textarea::new(&self.turn_hist_in)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("turn-hist-fetch")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(8.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .hover(|d| d.bg(th.hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child("查询")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.turn_history_fetch(cx);
                                }),
                            ),
                    ),
            );
        if self.turn_changes_unrecorded {
            turn_hist_el = turn_hist_el.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child("该回合无文件历史记录"),
            );
        }
        for change in self.turn_changes.clone() {
            let cpath = change.path.clone();
            turn_hist_el = turn_hist_el.child(
                div()
                    .id("turn-change-row")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(change.path.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(format!("{} +{} -{}", change.status, change.additions, change.deletions)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if let Some(sid) = this.selected.clone() {
                                let n = this.turn_hist_number;
                                this.change_diff_path = cpath.clone();
                                this.change_diff_loading = true;
                                this.change_diff_text.clear();
                                this.turn_diff = Some((n, cpath.clone()));
                                this.turn_diff_start.clear();
                                this.turn_diff_end.clear();
                                this.turn_diff_rows.clear();
                                this.turn_diff_ready = false;
                                this.turn_diff_path = cpath.clone();
                                this.change_diff_path = cpath.clone();
                                this.panel_page = PanelPage::TurnDiff;
                                this.panel_open = true;
                                let _ = this.cmd_tx.send(UiCmd::TurnDiffFetch(sid, n, cpath.clone()));
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(12.))
                    .py(px(8.))
                    .bg(th.sidebar_bg)
                    .border_b(px(1.))
                    .border_color(th.line)
                    .child(div().text_size(px(13.)).text_color(th.text).child(t(self.locale(), "hdr.changes")))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(format!(
                                "{}{}",
                                rows.len(),
                                if self.git_branch.is_empty() {
                                    String::new()
                                } else {
                                    format!(
                                        " · {} +{} -{} ↑{} ↓{}",
                                        self.git_branch,
                                        self.git_additions,
                                        self.git_deletions,
                                        self.git_ahead,
                                        self.git_behind
                                    )
                                }
                            )),
                    )
                    .when(!self.git_pr_url.is_empty(), |d| {
                        let pr_url = self.git_pr_url.clone();
                        d.child(
                            div()
                                .id("changes-pr")
                                .h(px(26.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .rounded(px(8.))
                                .bg(th.bg)
                                .border(px(1.))
                                .border_color(th.line)
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(th.accent)
                                .hover(|x| x.bg(th.hover))
                                .child(self.git_pr_label.clone())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_this, _ev, _w, cx| {
                                        open_url(&pr_url);
                                        cx.notify();
                                    }),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("changes-view-mode")
                            .h(px(26.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .hover(|x| x.bg(th.hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(if self.changes_tree_mode { "树" } else { "列表" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.changes_tree_mode = !this.changes_tree_mode;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("changes-refresh")
                            .h(px(26.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .bg(th.bg)
                            .border(px(1.))
                            .border_color(th.line)
                            .hover(|x| x.bg(th.hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child("刷新")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.changes_loading = true;
                                    match this.selected.clone() {
                                        Some(sid) if !sid.is_empty() => {
                                            let r = this.session_workspace_root();
                                            let _ = this.cmd_tx.send(UiCmd::RefreshGitStatus(sid, r));
                                        }
                                        _ => {
                                            let r = this.session_workspace_root();
                                            let _ = this.cmd_tx.send(UiCmd::RefreshChanges(r));
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .child(list)
            .child(ops_bar)
            .child(turn_hist_el)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .border_t(px(1.))
                    .border_color(th.line)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px(px(12.))
                            .py(px(8.))
                            .bg(th.sidebar_bg)
                            .border_b(px(1.))
                            .border_color(th.line)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(diff_title),
                            )
                            .when(!self.change_diff_path.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id("diff-wrap-toggle")
                                        .px(px(8.))
                                        .py(px(3.))
                                        .rounded(px(8.))
                                        .bg(th.bg)
                                        .border(px(1.))
                                        .border_color(th.line)
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .text_color(th.muted)
                                        .hover(|x| x.bg(th.hover))
                                        .child(if self.diff_wrap { "不换行" } else { "换行" })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, _w, cx| {
                                                this.diff_wrap = !this.diff_wrap;
                                                cx.notify();
                                            }),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("change-diff-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.change_diff_scroll)
                            .px(px(10.))
                            .py(px(8.))
                            .child({
                                let mut diff_col = div().flex().flex_col();
                                if self.change_diff_loading {
                                    diff_col = diff_col.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(th.muted)
                                            .child("加载中…"),
                                    );
                                } else {
                                    let (mut old_no, mut new_no) = (0i64, 0i64);
                                    for dline in self.change_diff_text.lines() {
                                        if let Some(rest) = dline.strip_prefix("@@") {
                                            if let Some((o, n)) = parse_diff_hunk_header(rest) {
                                                old_no = o;
                                                new_no = n;
                                            }
                                            diff_col = diff_col.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_family(code_font_name())
                                                    .text_color(th.faint)
                                                    .child(dline.to_string()),
                                            );
                                        } else if let Some(rest) = dline.strip_prefix('+') {
                                            new_no += 1;
                                            diff_col = diff_col.child(diff_line_row(
                                                Some(new_no),
                                                None,
                                                '+',
                                                rest,
                                                th,
                                                self.diff_wrap,
                                            ));
                                        } else if let Some(rest) = dline.strip_prefix('-') {
                                            old_no += 1;
                                            diff_col = diff_col.child(diff_line_row(
                                                None,
                                                Some(old_no),
                                                '-',
                                                rest,
                                                th,
                                                self.diff_wrap,
                                            ));
                                        } else if dline.starts_with('\\') {
                                            diff_col = diff_col.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_family(code_font_name())
                                                    .text_color(th.faint)
                                                    .child(dline.to_string()),
                                            );
                                        } else {
                                            old_no += 1;
                                            new_no += 1;
                                            diff_col = diff_col.child(diff_line_row(
                                                Some(old_no),
                                                Some(new_no),
                                                ' ',
                                                dline,
                                                th,
                                                self.diff_wrap,
                                            ));
                                        }
                                    }
                                }
                                diff_col
                            }),
                    ),
            )
            .into_any_element()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelTab {
    pub page: PanelPage,
    pub key: String,
    pub browser_id: String,
    pub seq: u64,
    pub agent_id: String,
    pub parent_id: String,
}

#[derive(Clone)]
pub struct FilePanelPayload {
    pub path: Option<PathBuf>,
    pub kind: Option<PreviewKind>,
    pub scroll: (f32, f32),
    pub truncated: Option<(u64, u64)>,
}

#[derive(Clone)]
pub struct SidePanelPayload {
    pub agent: Option<String>,
    pub session: Option<String>,
    pub view: Value,
    pub loaded: bool,
    pub error: Option<String>,
    pub input: Option<String>,
    pub running: bool,
    pub scroll: (f32, f32),
    pub active_ix: usize,
}

pub struct PanelTabGhost {
    pub title: String,
}

impl Render for PanelTabGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("panel-tab-ghost")
            .h(px(28.))
            .max_w(px(168.))
            .flex()
            .items_center()
            .gap_1()
            .px(px(8.))
            .rounded(px(8.))
            .child(div().text_size(px(13.)).child(self.title.clone()))
    }
}

#[derive(Clone)]
pub struct PanelSnapshot {
    pub tabs: Vec<PanelTab>,
    pub active: Option<usize>,
    pub panel_open: bool,
    pub panel_expanded: bool,
    pub preview_width: f32,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub git_status: Option<String>,
    pub child_count: Option<u64>,
}

pub fn panel_tab_props(tab_type: &str) -> Option<&'static str> {
    match tab_type {
        "file" => Some("file"),
        "diff" => Some("diff"),
        "files" => Some("files"),
        "context" => Some("context"),
        "inspector" => Some("inspector"),
        "browser" => Some("browser"),
        "agent" => Some("agent"),
        "btw" => Some("btw"),
        "compaction" => Some("compaction"),
        "term" => Some("term"),
        "turn-diff" => Some("turn-diff"),
        "activity" | "overview" => Some("activity"),
        _ => None,
    }
}

impl Desktop {
    pub fn panel_activity_page(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale();
        let ws_name = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| {
                let r = if s.workspace_root.is_empty() {
                    &s.cwd
                } else {
                    &s.workspace_root
                };
                path_basename(r)
            })
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path_basename(&workspace_root()));
        let changes_count = self.changes.len();
        let branch = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .and_then(|s| s.worktree.as_ref())
            .and_then(|w| w.get("branch"))
            .and_then(Value::as_str)
            .unwrap_or("main")
            .to_string();

        let mut col = div()
            .id("panel-activity-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(14.))
            .bg(th.bg);

        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .pb(px(10.))
                .border_b_1()
                .border_color(th.line)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(svg().path("kimi/folder.svg").size(px(14.)).text_color(th.muted))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.text_strong)
                                .truncate()
                                .child(ws_name),
                        ),
                )
                .child(
                    div()
                        .id("activity-open-changes")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(7.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(svg().path("kimi/git-branch-cloud.svg").size(px(12.)).text_color(th.muted))
                        .child(div().text_size(px(12.)).text_color(th.muted).child(branch))
                        .when(changes_count > 0, |d| {
                            d.child(div().text_size(px(11.)).text_color(th.accent).child(format!("{changes_count}")))
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.open_panel_page(PanelPage::Changes, cx);
                            }),
                        ),
                ),
        );

        let all_tasks: Vec<TaskRow> = self
            .selected
            .as_ref()
            .and_then(|id| self.tasks_by_session.get(id))
            .map(|by_agent| by_agent.values().flat_map(|v| v.iter().cloned()).collect())
            .unwrap_or_default();
        let tasks_len = all_tasks.len();
        let running_count = all_tasks
            .iter()
            .filter(|t| t.state.eq_ignore_ascii_case("running") || t.state.eq_ignore_ascii_case("pending"))
            .count()
            + if self.is_running { 1 } else { 0 };
        let mut signal = div().flex().items_center().gap(px(2.)).h(px(16.));
        for h in [6.0f32, 12.0, 9.0, 15.0, 7.0, 11.0, 5.0] {
            let active_bar = self.is_running || tasks_len > 0;
            signal = signal.child(
                div()
                    .w(px(3.))
                    .h(px(if active_bar { h } else { 4.0 }))
                    .rounded(px(2.))
                    .bg(if active_bar { th.accent } else { th.line_strong }),
            );
        }
        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.text_strong)
                                .child(if locale == Locale::Zh {
                                    format!("并行任务 {running_count}/{tasks_len}")
                                } else {
                                    format!("Parallel jobs {running_count}/{tasks_len}")
                                }),
                        )
                        .child(signal),
                ),
        );

        if !all_tasks.is_empty() {
            for (tix, task) in all_tasks.iter().take(6).enumerate() {
                let is_live = task.state.eq_ignore_ascii_case("running")
                    || task.state.eq_ignore_ascii_case("pending");
                let icon_path = if is_live {
                    "kimi/clock.svg"
                } else if task.state.eq_ignore_ascii_case("failed") {
                    "kimi/warning.svg"
                } else {
                    "kimi/circle-check.svg"
                };
                let icon_color = if is_live {
                    th.accent
                } else if task.state.eq_ignore_ascii_case("failed") {
                    th.danger
                } else {
                    th.success
                };
                col = col.child(
                    div()
                        .id(("activity-job-card", tix))
                        .min_h(px(64.))
                        .p(px(10.))
                        .rounded(px(11.))
                        .border_1()
                        .border_color(if is_live { th.accent } else { th.line })
                        .bg(if is_live { th.selected_soft } else { th.sidebar_bg })
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(32.))
                                .h(px(32.))
                                .flex_none()
                                .rounded(px(9.))
                                .bg(th.bg)
                                .border_1()
                                .border_color(th.line)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(svg().path(icon_path).size(px(15.)).text_color(icon_color)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.text_strong)
                                        .child(if task.description.is_empty() {
                                            task.task_id.clone()
                                        } else {
                                            task.description.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(th.muted)
                                        .child(task.state.clone()),
                                ),
                        ),
                );
            }
        } else {
            col = col.child(
                div()
                    .p(px(12.))
                    .rounded(px(11.))
                    .border_1()
                    .border_color(th.line)
                    .bg(th.sidebar_bg)
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(if locale == Locale::Zh {
                        "当前没有后台并行任务"
                    } else {
                        "No background jobs running"
                    }),
            );
        }

        let goal_summary = self
            .goal_text
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(if locale == Locale::Zh { "未设置目标" } else { "No goal set" })
            .to_string();
        let todo_done = self
            .todo_items
            .iter()
            .filter(|(_, st)| matches!(st.as_str(), "completed" | "done"))
            .count();
        let plan_armed = self.current_plan_mode();
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pt(px(8.))
                .border_t_1()
                .border_color(th.line)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.text_strong)
                                .child(if locale == Locale::Zh { "任务网格" } else { "Work grid" }),
                        )
                        .child(
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(5.))
                                .bg(th.warning_soft)
                                .text_size(px(11.))
                                .text_color(th.warning)
                                .child(format!("{todo_done}/{} Todo", self.todo_items.len())),
                        ),
                )
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(th.line)
                        .bg(th.sidebar_bg)
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.muted)
                                .child(if locale == Locale::Zh { "Goal 目标" } else { "Goal" }),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text_strong)
                                .child(goal_summary),
                        ),
                )
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(if plan_armed { th.accent } else { th.line })
                        .bg(if plan_armed { th.selected_soft } else { th.sidebar_bg })
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.text_strong)
                                .child(if locale == Locale::Zh { "Plan 计划模式" } else { "Plan mode" }),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(if plan_armed { th.accent } else { th.muted })
                                .child(if plan_armed {
                                    if locale == Locale::Zh { "已开启" } else { "On" }
                                } else if locale == Locale::Zh {
                                    "未开启"
                                } else {
                                    "Off"
                                }),
                        ),
                ),
        );

        let recent_events: Vec<(String, String)> = self
            .lines
            .iter()
            .rev()
            .filter(|l| matches!(l.kind, 2 | 3 | 4))
            .take(6)
            .map(|l| {
                let kind_label = match l.kind {
                    2 => if locale == Locale::Zh { "思考" } else { "Thinking" },
                    3 => if locale == Locale::Zh { "工具" } else { "Tool" },
                    _ => if locale == Locale::Zh { "输出" } else { "Reply" },
                };
                let summary: String = l.text.trim().chars().take(48).collect();
                (kind_label.to_string(), summary)
            })
            .collect();
        let follow_on = self.activity_follow;
        let mut feed_card = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(8.))
            .border_t_1()
            .border_color(th.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.text_strong)
                            .child(if locale == Locale::Zh { "实时记录" } else { "Activity feed" }),
                    )
                    .child(
                        div()
                            .id("activity-follow-toggle")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(if follow_on { th.accent } else { th.muted })
                            .hover(|d| d.bg(th.hover))
                            .child(if follow_on {
                                if locale == Locale::Zh { "暂停跟随" } else { "Pause follow" }
                            } else if locale == Locale::Zh {
                                "继续跟随"
                            } else {
                                "Follow"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.activity_follow = !this.activity_follow;
                                    cx.notify();
                                }),
                            ),
                    ),
            );
        if recent_events.is_empty() {
            feed_card = feed_card.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(if locale == Locale::Zh { "暂无实时事件" } else { "No recent events" }),
            );
        } else {
            for (eix, (kind_label, summary)) in recent_events.iter().enumerate() {
                feed_card = feed_card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(6.))
                                .h(px(6.))
                                .flex_none()
                                .rounded_full()
                                .bg(if eix == 0 { th.accent } else { th.line_strong }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(if eix == 0 { th.accent } else { th.muted })
                                .child(kind_label.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(summary.clone()),
                        ),
                );
            }
        }
        col = col.child(feed_card);

        let used_tok = self
            .context_summary
            .as_ref()
            .and_then(|s| s.get("tokens"))
            .and_then(|t| t.get("used"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let max_tok = self
            .context_summary
            .as_ref()
            .and_then(|s| s.get("tokens"))
            .and_then(|t| t.get("max"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let pct = if max_tok > 0 {
            ((used_tok as f64 / max_tok as f64) * 100.0).clamp(0.0, 100.0) as u32
        } else {
            0
        };
        col = col.child(
            div()
                .id("activity-open-context")
                .p(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(th.line)
                .bg(th.bg)
                .hover(|d| d.bg(th.hover))
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.text)
                                .child(t(locale, "inspector.title")),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.accent)
                                .child(format!("{pct}%")),
                        ),
                )
                .child(
                    div()
                        .h(px(6.))
                        .w_full()
                        .rounded(px(4.))
                        .bg(th.well)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative((pct as f32 / 100.0).max(0.01)))
                                .bg(th.accent),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.open_panel_page(PanelPage::Context, cx);
                    }),
                ),
        );

        col.into_any_element()
    }
}
