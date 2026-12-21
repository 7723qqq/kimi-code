//! Desktop methods ported from renderer/components/panel/panelAdapters.rs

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
        let ops_bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(10.))
            .py(px(6.))
            .border_t(px(0.5))
            .border_color(th.line)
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
                    .rounded(px(6.))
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
                    .rounded(px(6.))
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
                            .px(px(10.))
                            .py(px(3.))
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
                        let (glyph, gcolor): (&str, Hsla) = match row.status.as_str() {
                            "M" | "modified" => ("M", th.warning),
                            "A" | "added" => ("+", th.success),
                            "D" | "deleted" => ("−", th.danger),
                            "R" | "renamed" => ("→", th.muted),
                            "C" | "conflicted" => ("C", th.danger),
                            "?" | "??" => ("?", th.muted),
                            "untracked" => ("+", th.success),
                            "!" | "ignored" => ("I", th.faint),
                            "clean" => ("·", th.faint),
                            _ => ("?", th.muted),
                        };
                        list = list.child(
                            div()
                                .id("change-tree-row")
                                .px(px(10.))
                                .pl(px(28.))
                                .py(px(3.))
                                .flex()
                                .gap_2()
                                .items_center()
                                .cursor_pointer()
                                .when(active, |d| d.bg(th.raised))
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
                                        .text_color(th.text)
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
            let (glyph, gcolor): (&str, Hsla) = match row.status.as_str() {
                "M" | "modified" => ("M", th.warning),
                "A" | "added" => ("+", th.success),
                "D" | "deleted" => ("−", th.danger),
                "R" | "renamed" => ("→", th.muted),
                "C" | "conflicted" => ("C", th.danger),
                "?" | "??" => ("?", th.muted),
                "untracked" => ("+", th.success),
                "!" | "ignored" => ("I", th.faint),
                "clean" => ("·", th.faint),
                _ => ("?", th.muted),
            };
            let active = path == selected_path;
            list = list.child(
                div()
                    .id(("change-row", ix))
                    .px(px(10.))
                    .py(px(3.))
                    .flex()
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.raised))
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
                            .text_size(px(12.))
                            .text_color(th.text)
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
            .px(px(10.))
            .py(px(6.))
            .border_t(px(0.5))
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
                            .rounded(px(6.))
                            .border(px(0.5))
                            .border_color(th.line_strong)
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
                            .rounded(px(6.))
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
                    .px(px(4.))
                    .py(px(2.))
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
                    .px(px(10.))
                    .py(px(8.))
                    .border_b(px(0.5))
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
                                .rounded(px(6.))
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
                            .rounded(px(6.))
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
                            .rounded(px(6.))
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
                    .border_t(px(0.5))
                    .border_color(th.line)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px(px(10.))
                            .py(px(6.))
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
                                        .py(px(2.))
                                        .rounded(px(4.))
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
