//! Desktop methods ported from chat/ChatPane.rs
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::{HashMap, HashSet};
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::packages::app_client::src::composables::useGoalActions::{
    valid_goal_objective, GOAL_OBJECTIVE_MAX_LENGTH,
};
use crate::packages::app_components::src::chat::dock::{
    GoalPanel, PlanPanel, SubagentGrid, TasksPane, TodoCard, WorkPanelHead, WorkPill,
};
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {
    pub fn content_main_el(&mut self, th: Theme, window: &mut Window, cx: &mut Context<Self>, show_empty_state: bool, show_loading: bool, turn_rows: Vec<AnyElement>, toc_el: AnyElement, agent_tabs_el: Option<AnyElement>, composer_card: AnyElement, wt_card_el: Option<AnyElement>, approval_card: Option<AnyElement>, vw: f32, vh: f32) -> AnyElement {
        let content_main: AnyElement = if show_empty_state {
            let ws_label = path_basename(&workspace_root());
            let wordmark_w = (304.0f32).min(0.62 * vw);
            let mut col = div()
                .flex()
                .flex_col()
                .items_center()
                .w_full()
                .h_full()
                .child(div().flex_1().w_full());
            if self.starting {
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .pb(px(16.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .line_height(px(30.))
                                .text_color(th.muted)
                                .child("◌"),
                        )
                        .child(
                            div()
                                .text_size(px(30.))
                                .line_height(px(36.))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(th.muted)
                                .child("正在创建对话…"),
                        ),
                );
            } else {
                let hero_el: AnyElement = if self.selected.is_none() {
                    let ws_root = workspace_root();
                    let norm_key = |p: &str| -> String {
                        let mut s = p.replace('\\', "/");
                        while s.len() > 1 && s.ends_with('/') {
                            s.pop();
                        }
                        let mut ch: Vec<char> = s.chars().collect();
                        if ch.len() >= 2 && ch[0].is_ascii_alphabetic() && ch[1] == ':' {
                            ch[0] = ch[0].to_ascii_lowercase();
                        }
                        ch.into_iter().collect()
                    };
                    let mut dirs: Vec<String> = vec![ws_root.clone()];
                    if let Some(items) = self
                        .settings_data
                        .get("workspaces")
                        .and_then(|d| d.get("items"))
                        .and_then(Value::as_array)
                    {
                        if let Some(ws) = items.iter().find(|w| {
                            w.get("root")
                                .and_then(Value::as_str)
                                .map(|r| norm_key(r) == norm_key(&ws_root))
                                .unwrap_or(false)
                        }) {
                            if let Some(extra) =
                                ws.get("additional_dirs").and_then(Value::as_array)
                            {
                                for d in extra.iter().filter_map(Value::as_str) {
                                    if !dirs.iter().any(|x| norm_key(x) == norm_key(d)) {
                                        dirs.push(d.to_string());
                                    }
                                }
                            }
                        }
                    }
                    let native_of = |p: &str| -> String {
                        if cfg!(windows) {
                            p.replace('/', "\\")
                        } else {
                            p.to_string()
                        }
                    };
                    let mut home = div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .px(px(16.))
                        .pb(px(16.))
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.text_strong)
                                .child(ws_label.clone()),
                        );
                    if !dirs.is_empty() {
                        let mut dirs_col = div()
                            .id("ws-home-dirs")
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.))
                            .max_w(px(560.))
                            .max_h(px(120.))
                            .overflow_y_scroll();
                        for (dix, dir) in dirs.iter().enumerate() {
                            let mut drow = div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap_2()
                                .max_w_full()
                                .flex_none()
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.))
                                        .font_family(code_font_name())
                                        .text_color(th.faint)
                                        .child(native_of(dir)),
                                );
                            if crate::apps::desktop::src::renderer::components::chat::WorkspaceHome::show_primary_badge(dix, dirs.len()) {
                                drow = drow.child(
                                    div()
                                        .h(px(18.))
                                        .px(px(6.))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(th.subtle)
                                        .border(px(1.))
                                        .border_color(th.line)
                                        .flex()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(th.muted)
                                                .child(self.tr_text("主目录")),
                                        ),
                                );
                            }
                            dirs_col = dirs_col.child(drow);
                        }
                        home = home.child(dirs_col);
                    }
                    let mut actions_row = div().flex().flex_row().items_center().gap_2().mt(px(8.));
                    if !self.open_apps.is_empty()
                        && crate::apps::desktop::src::renderer::components::chat::WorkspaceHome::show_open_in_menu(
                            &crate::apps::desktop::src::renderer::components::chat::WorkspaceHome::Props {
                                workspaceName: Some(ws_label.clone()),
                                workspaceRoot: Some(ws_root.clone()),
                                workspaceDirs: dirs.clone(),
                                workspaceHostId: None,
                            },
                        )
                    {
                        let pref_app: String = {
                            let saved = read_local_json("desktop-prefs.json")
                                .get("openInDefaultTarget")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            if !saved.is_empty() && self.open_apps.iter().any(|a| a == &saved) {
                                saved
                            } else {
                                self.open_apps.first().cloned().unwrap_or_default()
                            }
                        };
                        let root_for_open = ws_root.clone();
                        let pref_for_click = pref_app.clone();
                        let mut openin = div()
                            .id("ws-home-openin")
                            .relative()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(26.))
                            .rounded(px(8.))
                            .border(px(1.))
                            .border_color(th.line)
                            .bg(th.bg)
                            .shadow_sm()
                            .child(
                                div()
                                    .id("ws-home-openin-main")
                                    .h_full()
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(th.hover))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(th.muted)
                                            .child(open_app_label(&pref_app).to_string()),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            open_in_app_local(&pref_for_click, &root_for_open);
                                            this.ws_home_openin_open = false;
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .child(div().w(px(1.)).h(px(16.)).bg(th.line))
                            .child(
                                div()
                                    .id("ws-home-openin-caret")
                                    .w(px(22.))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(th.hover))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(th.muted)
                                            .child("⌄"),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            cx.stop_propagation();
                                            this.ws_home_openin_open = !this.ws_home_openin_open;
                                            cx.notify();
                                        }),
                                    ),
                            );
                        if self.ws_home_openin_open {
                            let mut menu = div()
                                .id("ws-home-openin-menu")
                                .absolute()
                                .top(px(30.))
                                .right(px(0.))
                                .w(px(200.))
                                .rounded(px(10.))
                                .bg(th.bg)
                                .border(px(1.))
                                .border_color(th.line)
                                .shadow_sm()
                                .flex()
                                .flex_col()
                                .py(px(4.));
                            for (aix, app) in self.open_apps.iter().enumerate() {
                                let app_c = app.clone();
                                let root_c = ws_root.clone();
                                menu = menu.child(
                                    div()
                                        .id(("ws-home-openin-item", aix))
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
                                                .child(open_app_label(app).to_string()),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                open_in_app_local(&app_c, &root_c);
                                                this.ws_home_openin_open = false;
                                                cx.notify();
                                            }),
                                        ),
                                );
                            }
                            menu = menu.child(div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(th.line));
                            let root_copy = ws_root.clone();
                            let native_copy = native_of(&ws_root);
                            menu = menu.child(
                                div()
                                    .id("ws-home-openin-copy")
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
                                            .child(self.tr_text("复制路径")),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            let _ = root_copy;
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                native_copy.clone(),
                                            ));
                                            this.ws_home_openin_open = false;
                                            cx.notify();
                                        }),
                                    ),
                            );
                            openin = openin.child(menu);
                        }
                        actions_row = actions_row.child(openin);
                    }
                    let term_open_now =
                        self.panel_open && self.panel_page == PanelPage::Terminal;
                    actions_row = actions_row.child(
                        div()
                            .id("ws-home-terminal-btn")
                            .h(px(26.))
                            .px(px(12.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(8.))
                            .border(px(1.))
                            .border_color(th.line)
                            .bg(th.bg)
                            .shadow_sm()
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .when(term_open_now, |d| d.bg(th.well))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .font_family(code_font_name())
                                    .text_color(th.muted)
                                    .child(">"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(th.muted)
                                    .child(self.tr_text(if term_open_now {
                                        "关闭终端"
                                    } else {
                                        "打开终端"
                                    })),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    if this.panel_open && this.panel_page == PanelPage::Terminal {
                                        this.panel_open = false;
                                    } else {
                                        this.open_panel_page(PanelPage::Terminal, cx);
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                    home = home.child(actions_row);
                    let recent_items: Vec<(String, bool)> = self
                        .sessions
                        .iter()
                        .take(5)
                        .map(|s| {
                            let label = if s.title.is_empty() {
                                "(无标题)".to_string()
                            } else {
                                s.title.clone()
                            };
                            (label, s.archived)
                        })
                        .collect();
                    if !recent_items.is_empty() {
                        home = home.child(
                            crate::packages::app_components::src::chat::WorkspaceRecentSessions::workspace_recent_sessions_el(
                                &recent_items,
                                th,
                            )
                            .w_full()
                            .max_w(px(560.))
                            .mt(px(8.)),
                        );
                    }
                    home.into_any_element()
                } else {
                    div()
                        .w(px(wordmark_w))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .pb(px(16.))
                        .child(
                            crate::packages::app_components::src::KimiMascot::kimi_mascot_el(64., th)
                                .rounded(px(14.))
                                .bg(th.accent)
                                .text_size(px(28.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(hsla(0.0, 0.0, 1.0, 1.0)),
                        )
                        .child(
                            crate::packages::app_components::src::KimiCodeWordmark::kimi_code_wordmark_el(th),
                        )
                        .into_any_element()
                };
                col = col
                    .child(hero_el)
                    .child(
                        div()
                            .w_full()
                            .max_w(px(READ_COL_W))
                            .px(px(16.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .pl(px(16.))
                                    .h(px(36.))
                                    .child(
                                        div()
                                            .id("ws-chip")
                                            .h(px(28.))
                                            .px(px(8.))
                                            .rounded(px(10.))
                                            .bg(th.selected)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .cursor_pointer()
                                            .hover(|d| d.bg(th.selected_hover))
                                            .child(
                                                div()
                                                    .w(px(16.))
                                                    .h(px(16.))
                                                    .flex_none()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(14.))
                                                    .text_color(th.muted)
                                                    .child("🗀"),
                                            )
                                            .child(
                                                div()
                                                    .max_w(px(320.))
                                                    .truncate()
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(th.text)
                                                    .child(ws_label),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(th.faint)
                                                    .child("⌄"),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    this.ws_menu_for = None;
                                                    this.panel_open = true;
                                                    this.panel_page = PanelPage::Settings;
                                                    this.settings_section = "workspaces".to_string();
                                                    this.settings_error = None;
                                                    this.status = this.tr("ws.open_settings_hint").into();
                                                    cx.notify();
                                                }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("ws-add-chip")
                                            .h(px(28.))
                                            .px(px(8.))
                                            .rounded(px(10.))
                                            .border(px(1.))
                                            .border_color(th.line)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .cursor_pointer()
                                            .hover(|d| d.bg(th.hover))
                                            .child(
                                                div()
                                                    .text_size(px(15.))
                                                    .text_color(th.muted)
                                                    .child("+"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .text_color(th.muted)
                                                    .child(t(self.locale(), "hdr.add_project")),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    this.panel_open = true;
                                                    this.panel_page = PanelPage::Settings;
                                                    this.settings_section = "workspaces".to_string();
                                                    this.settings_error = None;
                                                    cx.notify();
                                                }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("wt-env-chip")
                                            .h(px(28.))
                                            .px(px(8.))
                                            .rounded(px(10.))
                                            .border(px(1.))
                                            .border_color(th.line)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .cursor_pointer()
                                            .hover(|d| d.bg(th.hover))
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .text_color(th.muted)
                                                    .child({
                                                        let eff = self.wt_effective_worktree();
                                                        format!(
                                                            "{}: {}",
                                                            t(self.locale(), "wt.env_label"),
                                                            t(
                                                                self.locale(),
                                                                if eff {
                                                                    "wt.env_worktree"
                                                                } else {
                                                                    "wt.env_local"
                                                                }
                                                            )
                                                        )
                                                    }),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    if this.wt_env_worktree {
                                                        this.wt_env_worktree = false;
                                                    } else {
                                                        match this.wt_availability() {
                                                            "available" => {
                                                                this.wt_env_worktree = true;
                                                                let root = workspace_root();
                                                                this.wt_branches_root = root.clone();
                                                                let _ = this
                                                                    .cmd_tx
                                                                    .send(UiCmd::FetchGitBranches(root));
                                                            }
                                                            "notGitRepo" => {
                                                                this.status = t(this.locale(), "wt.env_not_git").into();
                                                            }
                                                            "loading" => {
                                                                this.status = t(this.locale(), "wt.env_checking").into();
                                                            }
                                                            _ => {
                                                                this.status = t(this.locale(), "wt.env_failed").into();
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                }),
                                            ),
                                    ),
                            ),
                    );
            }
            if self.wt_effective_worktree() {
                if let Some(sel) = self
                    .wt_branches_info()
                    .and_then(|i| self.wt_resolve_branch(i))
                {
                    let can_inc = self.wt_can_include(&sel);
                    let has_remote = self.wt_selected_remote_ref(&sel).is_some();
                    let mut brow = div().flex().flex_row().items_center().gap_2();
                    brow = brow.child(
                        div()
                            .id("wt-branch-chip")
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(px(10.))
                            .border(px(1.))
                            .border_color(th.line)
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(th.muted)
                                    .child(format!(
                                        "{}: {} ⌄",
                                        t(self.locale(), "wt.branch_label"),
                                        sel
                                    )),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    let names: Vec<String> = this
                                        .wt_branches_info()
                                        .and_then(|i| i.get("branches"))
                                        .and_then(Value::as_array)
                                        .map(|arr| {
                                            arr.iter()
                                                .filter_map(|b| {
                                                    b.get("name")
                                                        .and_then(Value::as_str)
                                                        .map(|s| s.to_string())
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    if !names.is_empty() {
                                        let cur = this
                                            .wt_branches_info()
                                            .and_then(|i| this.wt_resolve_branch(i));
                                        let next = match cur {
                                            Some(c) => {
                                                let ix = names
                                                    .iter()
                                                    .position(|n| n == &c)
                                                    .unwrap_or(0);
                                                names[(ix + 1) % names.len()].clone()
                                            }
                                            None => names[0].clone(),
                                        };
                                        this.wt_branch_pick = Some(next.clone());
                                        if !this.wt_can_include(&next) {
                                            this.wt_include_local = false;
                                        }
                                        let root = workspace_root();
                                        this.wt_persist_prefs(&root);
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                    if can_inc {
                        let on = self.wt_include_local;
                        brow = brow.child(
                            div()
                                .id("wt-include-chip")
                                .h(px(28.))
                                .px(px(8.))
                                .rounded(px(10.))
                                .border(px(1.))
                                .border_color(th.line)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .when(on, |d| d.bg(th.selected))
                                .hover(|d| d.bg(th.hover))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(th.muted)
                                        .child(t(self.locale(), "wt.include_local")),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        this.wt_include_local = !this.wt_include_local;
                                        let root = workspace_root();
                                        this.wt_persist_prefs(&root);
                                        cx.notify();
                                    }),
                                ),
                        );
                    }
                    if has_remote {
                        let on = self.wt_use_remote;
                        brow = brow.child(
                            div()
                                .id("wt-remote-chip")
                                .h(px(28.))
                                .px(px(8.))
                                .rounded(px(10.))
                                .border(px(1.))
                                .border_color(th.line)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .when(on, |d| d.bg(th.selected))
                                .hover(|d| d.bg(th.hover))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(th.muted)
                                        .child(t(self.locale(), "wt.use_remote")),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        this.wt_use_remote = !this.wt_use_remote;
                                        let root = workspace_root();
                                        this.wt_persist_prefs(&root);
                                        cx.notify();
                                    }),
                                ),
                        );
                    } else {
                        brow = brow.child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.muted)
                                .child(t(self.locale(), "wt.no_remote")),
                        );
                    }
                    col = col.child(
                        div()
                            .w_full()
                            .max_w(px(READ_COL_W))
                            .px(px(16.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .pl(px(16.))
                                    .pt(px(6.))
                                    .child(brow),
                            ),
                    );
                }
            }
            if let Some(card) = wt_card_el {
                col = col.child(
                    div()
                        .w_full()
                        .max_w(px(READ_COL_W))
                        .px(px(16.))
                        .child(card),
                );
            }
            col
                .child(
                    div()
                        .w_full()
                        .max_w(px(READ_COL_W))
                        .px(px(16.))
                        .pb(px(12.))
                        .child(composer_card),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(READ_COL_W))
                                .px(px(16.))
                                .pt(px(16.))
                                .when(!self.sessions.is_empty(), |tail| {
                                    let mut tail = tail.child(
                                        div()
                                            .px(px(8.))
                                            .pb(px(4.))
                                            .text_size(px(12.))
                                            .line_height(px(16.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(th.faint)
                                            .child("最近会话"),
                                    );
                                    for (rix, s) in self.sessions.iter().take(5).enumerate() {
                                        let rid = s.id.clone();
                                        tail = tail.child(
                                            div()
                                                .id(("recent-session", rix))
                                                .w_full()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .px(px(8.))
                                                .py(px(6.))
                                                .rounded(px(6.))
                                                .hover(|d| d.bg(th.hover))
                                                .cursor_pointer()
                                                .child(
                                                    div()
                                                        .w(px(16.))
                                                        .flex_none()
                                                        .text_center()
                                                        .text_size(px(12.))
                                                        .text_color(th.muted)
                                                        .child("◉"),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .child(
                                                            div()
                                                                .whitespace_nowrap()
                                                                .text_size(px(13.))
                                                                .line_height(px(20.))
                                                                .text_color(th.text)
                                                                .child(s.title.clone()),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .text_size(px(12.))
                                                        .line_height(px(16.))
                                                        .text_color(th.faint)
                                                        .child(fmt_relative(&s.updated_at, self.locale())),
                                                )
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        this.open_session(rid.clone(), cx);
                                                    }),
                                                ),
                                        );
                                    }
                                    tail
                                }),
                        ),
                )
                .into_any_element()
        } else if show_loading {
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .size_full()
                .child(
                    crate::packages::app_components::src::GlobalLoading::global_loading_with_locale_el(
                        Some("session"),
                        0,
                        self.locale(),
                        th,
                    ),
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .w_full()
                .h_full()
                .child(
                    div()
                        .id("transcript-scroll")
                        .role(Role::List)
                        .absolute().top_0().left_0().right_0()
                        .bottom(px(self.dock_h.get() + 12.))
                        .overflow_hidden()
                        .track_focus(&self.transcript_selection_focus)
                        .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, window, cx| {
                            if event.button == MouseButton::Left { this.finish_transcript_selection(event.position, window, cx); }
                        }))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, window, cx| {
                            this.finish_transcript_selection(event.position, window, cx);
                        }))
                        .children(turn_rows)
                        .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.transcript.list)),
                )
                .child(agent_tabs_el.unwrap_or_else(|| div().into_any_element()))
                .child(toc_el)
                .child(self.native_selection_menu_el(th, window, cx))
                .when(self.pill_new && !self.lines.is_empty(), |main_col| {
                    main_col.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(self.dock_h.get() + 12.))
                            .flex()
                            .justify_center()
                            .child(
                                crate::packages::app_components::src::chat::JumpToBottomPill::jump_to_bottom_pill_el(
                                    true,
                                    Some(&self.tr_text("回到底部")),
                                    th,
                                )
                                .id("jump-pill")
                                .bg(th.surface)
                                .shadow_sm()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        this.transcript.follow();
                                        this.at_bottom = true;
                                        this.pill_new = false;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_row()
                        .justify_center()
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .max_w(px(768.))
                                .max_h(px((vh - 72.0).max(120.)))
                                .pr(px(8.))
                                .flex()
                                .flex_col()
                                .child(
                                    canvas(
                                        {
                                            let cell = self.dock_h.clone();
                                            move |bounds: Bounds<Pixels>,
                                                  _window: &mut Window,
                                                  _cx: &mut App| {
                                                let height = f32::from(bounds.size.height);
                                                if (cell.get() - height).abs() > 0.5 {
                                                    cell.set(height);
                                                    _window.refresh();
                                                }
                                            }
                                        },
                                        |_bounds: Bounds<Pixels>,
                                         _state: (),
                                         _window: &mut Window,
                                         _cx: &mut App| {},
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .bottom_0(),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(-48.))
                                        .left_0()
                                        .right_0()
                                        .h(px(72.))
                                        .bg(linear_gradient(
                                            180.,
                                            linear_color_stop(crate::packages::app_ui::src::theme::transparent_surface(th.bg), 0.),
                                            linear_color_stop(th.bg, 1.),
                                        )),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(24.))
                                        .left_0()
                                        .right_0()
                                        .bottom_0()
                                        .bg(th.bg),
                                )
                                .when_some(approval_card, |dock, card| {
                                    dock.child(div().w_full().px(px(16.)).child(card))
                                })
                                .when_some(wt_card_el, |dock, card| {
                                    dock.child(div().w_full().px(px(16.)).child(card))
                                })
                                                                .when(
                                    self.goal_text.is_some()
                                        || !self.todo_items.is_empty()
                                        || self.current_plan_mode()
                                        || self.dock_panel.is_some()
                                        || self.lines.iter().any(|l| {
                                            l.tool_name == "Bash"
                                                || l.tool_name == "exitplanmode"
                                                || l.tool_name == "ExitPlanMode"
                                                || l.tool_name == "plan"
                                        })
                                        || self.agents.iter().any(|a| a != "main")
                                        || self
                                            .selected
                                            .as_deref()
                                            .map(|sid| !self.tasks_of(sid, "main").is_empty())
                                            .unwrap_or(false),
                                    |dock| {
                                        let bash_rows: Vec<(String, String)> = self
                                            .lines
                                            .iter()
                                            .filter(|l| l.tool_name == "Bash")
                                            .map(|l| {
                                                let label = if !l.tool_summary.is_empty() {
                                                    l.tool_summary.clone()
                                                } else {
                                                    l.text.lines().next().unwrap_or("").to_string()
                                                };
                                                (label, l.tool_status.clone())
                                            })
                                            .collect();
                                        let bash_running = bash_rows
                                            .iter()
                                            .filter(|(_, s)| {
                                                !matches!(
                                                    s.as_str(),
                                                    "completed" | "done" | "failed" | "error" | "cancelled"
                                                ) && !s.is_empty()
                                            })
                                            .count();
                                        let subagent_rows: Vec<String> = self
                                            .agents
                                            .iter()
                                            .filter(|a| *a != "main")
                                            .cloned()
                                            .collect();
                                        let dock_sid =
                                            self.selected.clone().unwrap_or_default();
                                        let session_tasks: Vec<TaskRow> = if dock_sid.is_empty() {
                                            Vec::new()
                                        } else {
                                            self.tasks_of(&dock_sid, "main")
                                        };
                                        let use_task_table = !session_tasks.is_empty();
                                        let shell_tasks_raw: Vec<TaskRow> = session_tasks
                                            .iter()
                                            .filter(|task| {
                                                task.kind == "shell" || task.kind == "other"
                                            })
                                            .cloned()
                                            .collect();
                                        let shell_order_items: Vec<crate::packages::app_core::src::client::types::TaskItem> =
                                            shell_tasks_raw
                                                .iter()
                                                .map(|task| crate::packages::app_core::src::client::types::TaskItem {
                                                    id: task.task_id.clone(),
                                                    kind: task.kind.clone(),
                                                    state: match task.state.as_str() {
                                                        "running" => "run".to_string(),
                                                        "failed" | "error" => "fail".to_string(),
                                                        "cancelled" | "canceled" => "cancelled".to_string(),
                                                        _ => "done".to_string(),
                                                    },
                                                    createdAt: task.started_at.clone(),
                                                    completedAt: task.ended_at.clone(),
                                                    ..Default::default()
                                                })
                                                .collect();
                                        let shell_order = Self::sort_bash_panel_tasks(&shell_order_items);
                                        let shell_tasks: Vec<TaskRow> = shell_order
                                            .iter()
                                            .filter_map(|item| {
                                                shell_tasks_raw.iter().find(|r| r.task_id == item.id).cloned()
                                            })
                                            .collect();
                                        let side_agent_now =
                                            self.side_agent.clone().unwrap_or_default();
                                        let subagent_tasks: Vec<TaskRow> = session_tasks
                                            .iter()
                                            .filter(|task| {
                                                task.kind == "subagent"
                                                    && (side_agent_now.is_empty()
                                                        || task.child_agent_id != side_agent_now)
                                            })
                                            .cloned()
                                            .collect();
                                        let task_bash_running = shell_tasks
                                            .iter()
                                            .filter(|task| task.state == "running")
                                            .count();
                                        let task_subagent_running = subagent_tasks
                                            .iter()
                                            .filter(|task| task.state == "running")
                                            .count();
                                        let bash_pill_title = if use_task_table {
                                            if shell_tasks.iter().any(|task| task.kind == "other") {
                                                t(self.locale(), "tasks.dockTasks").to_string()
                                            } else {
                                                t(self.locale(), "tasks.dockBash").to_string()
                                            }
                                        } else {
                                            "Bash".to_string()
                                        };
                                        let plan_latest: Option<String> = self
                                            .lines
                                            .iter()
                                            .rev()
                                            .find(|l| {
                                                matches!(
                                                    l.tool_name.as_str(),
                                                    "exitplanmode" | "ExitPlanMode" | "plan" | "Plan"
                                                )
                                            })
                                            .map(|l| {
                                                if !l.tool_input_text.trim().is_empty() {
                                                    l.tool_input_text.clone()
                                                } else {
                                                    l.text.clone()
                                                }
                                            })
                                            .filter(|t| !t.trim().is_empty());
                                        let plan_visible =
                                            self.current_plan_mode() || plan_latest.is_some();
                                        let show_panel = self.dock_panel.is_some()
                                            && self.pending.is_none();
                                        let mut out = dock;
                                        if show_panel {
                                            let panel_kind =
                                                self.dock_panel.clone().unwrap_or_default();
                                            let mut panel = div()
                                                .w_full()
                                                .mb(px(8.))
                                                .rounded(px(12.))
                                                .border(px(1.))
                                                .border_color(th.line)
                                                .bg(th.bg)
                                                .px(px(12.))
                                                .py(px(8.))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|_this, _ev, _w, cx| {
                                                        cx.stop_propagation();
                                                    }),
                                                );
                                            let (ptitle, pmeta): (String, String) =
                                                match panel_kind.as_str() {
                                                    "bash" => (
                                                        bash_pill_title.clone(),
                                                        format!(
                                                            "{} {}",
                                                            if use_task_table {
                                                                task_bash_running
                                                            } else {
                                                                bash_running
                                                            },
                                                            t(self.locale(), "tasks.running")
                                                        ),
                                                    ),
                                                    "subagent" => (
                                                        t(self.locale(), "tasks.dockSubagent")
                                                            .to_string(),
                                                        format!(
                                                            "{} {}",
                                                            if use_task_table {
                                                                task_subagent_running
                                                            } else {
                                                                subagent_rows.len()
                                                            },
                                                            t(self.locale(), "tasks.running")
                                                        ),
                                                    ),
                                                    "todos" => {
                                                        let done = self
                                                            .todo_items
                                                            .iter()
                                                            .filter(|(_, s)| {
                                                                matches!(
                                                                    s.as_str(),
                                                                    "completed" | "done"
                                                                )
                                                            })
                                                            .count();
                                                        (
                                                            t(self.locale(), "tasks.todoProgressTitle").to_string(),
                                                            format!(
                                                                "{done}/{}",
                                                                self.todo_items.len()
                                                            ),
                                                        )
                                                    }
                                                    "goal" => {
                                                        let wall = self
                                                            .goal_active_since
                                                            .map(|t| {
                                                                let secs = t.elapsed().as_secs();
                                                                let (h, m, s) =
                                                                    (secs / 3600, (secs % 3600) / 60, secs % 60);
                                                                if self.ui_locale == "en" {
                                                                    format!("{h}h {m}m {s}s")
                                                                } else {
                                                                    format!("{h}小时 {m}分 {s}秒")
                                                                }
                                                            })
                                                            .unwrap_or_default();
                                                        (t(self.locale(), "status.goalLabel").to_string(), wall)
                                                    }
                                                    _ => (t(self.locale(), "status.planLabel").to_string(), String::new()),
                                                };
                                            let mut head = WorkPanelHead::work_panel_head_el(
                                                ptitle,
                                                Some(pmeta.as_str()),
                                                th,
                                            );
                                            if panel_kind == "goal" {
                                                let gstatus =
                                                    self.goal_status.clone().unwrap_or_default();
                                                if gstatus != "complete" && !self.goal_editing {
                                                    let btn_edit = self.settings_btn(
                                                        "dock-goal-edit",
                                                        t(self.locale(), "status.goalEdit"),
                                                        th,
                                                        cx,
                                                        |this, cx| {
                                                            this.goal_editing = true;
                                                            if let Some(g) = this.goal_text.clone() {
                                                                this.agent_prefill_pending.push((
                                                                    this.goal_edit_in.clone(),
                                                                    g,
                                                                ));
                                                            }
                                                            cx.notify();
                                                        },
                                                    );
                                                    head = head.child(btn_edit);
                                                    let btn_opt = self.settings_btn(
                                                        "dock-goal-optimize",
                                                        t(self.locale(), "status.goalOptimize"),
                                                        th,
                                                        cx,
                                                        |this, cx| {
                                                            let Some(obj) = this.goal_text.clone() else {
                                                                return;
                                                            };
                                                            let crit = this.goal_criterion.clone();
                                                            let seq = this.goal_optimize.open_for(obj.clone(), crit.clone());
                                                            if let Some(id) = this.selected.clone() {
                                                                let _ = this.cmd_tx.send(UiCmd::OptimizeGoal(
                                                                    id,
                                                                    obj,
                                                                    crit,
                                                                    None,
                                                                    seq,
                                                                ));
                                                            } else {
                                                                this.goal_optimize.apply_no_session(seq, this.locale());
                                                            }
                                                            cx.notify();
                                                        },
                                                    );
                                                    head = head.child(btn_opt);
                                                }
                                                if gstatus == "active" {
                                                    let btn_pause = self.settings_btn(
                                                        "dock-goal-pause",
                                                        t(self.locale(), "status.goalPause"),
                                                        th,
                                                        cx,
                                                        |this, cx| {
                                                            if let Some(id) = this.selected.clone() {
                                                                let _ = this.cmd_tx.send(UiCmd::GoalControl(id, "pause".into(), None));
                                                            }
                                                            cx.notify();
                                                        },
                                                    );
                                                    head = head.child(btn_pause);
                                                }
                                                if gstatus == "paused" || gstatus == "blocked" {
                                                    let btn_resume = self.settings_btn(
                                                        "dock-goal-resume",
                                                        t(self.locale(), "status.goalResume"),
                                                        th,
                                                        cx,
                                                        |this, cx| {
                                                            if let Some(id) = this.selected.clone() {
                                                                let _ = this.cmd_tx.send(UiCmd::GoalControl(id, "resume".into(), None));
                                                            }
                                                            cx.notify();
                                                        },
                                                    );
                                                    head = head.child(btn_resume);
                                                }
                                                if gstatus != "complete" {
                                                    let confirming = self.dock_goal_confirm;
                                                    let btn_cancel_goal = self.settings_btn(
                                                        "dock-goal-cancel",
                                                        if confirming {
                                                            t(self.locale(), "status.goalCancelConfirmYes")
                                                        } else {
                                                            t(self.locale(), "status.goalCancel")
                                                        },
                                                        th,
                                                        cx,
                                                        move |this, cx| {
                                                            if confirming {
                                                                this.dock_goal_confirm = false;
                                                                if let Some(id) = this.selected.clone() {
                                                                    let _ = this.cmd_tx.send(UiCmd::GoalControl(id, "cancel".into(), None));
                                                                }
                                                            } else {
                                                                this.dock_goal_confirm = true;
                                                            }
                                                            cx.notify();
                                                        },
                                                    );
                                                    head = head.child(btn_cancel_goal);
                                                }
                                            }
                                            if panel_kind == "plan"
                                                && self.current_plan_mode()
                                            {
                                                let btn_power = self.settings_btn(
                                                    "dock-plan-off",
                                                    t(self.locale(), "status.planOff"),
                                                    th,
                                                    cx,
                                                    |this, cx| {
                                                        if let Some(id) = this.selected.clone() {
                                                            let _ = this.cmd_tx.send(UiCmd::SetPlanMode(id, false));
                                                        }
                                                        cx.notify();
                                                    },
                                                );
                                                head = head.child(btn_power);
                                            }
                                            let btn_close_panel = self.settings_btn(
                                                "dock-panel-close",
                                                t(self.locale(), "common.close"),
                                                th,
                                                cx,
                                                |this, cx| {
                                                    this.set_dock_task_open(None); this.dock_panel = None;
                                                    this.goal_editing = false;
                                                    this.dock_goal_confirm = false;
                                                    cx.notify();
                                                },
                                            );
                                            head = head.child(btn_close_panel);
                                            panel = panel.child(head);
                                            let mut body = div()
                                                .id("dock-panel-scroll")
                                                .flex()
                                                .flex_col()
                                                .gap_1()
                                                .mt(px(6.))
                                                .max_h(px(260.))
                                                .overflow_y_scroll()
                                                .track_scroll(&self.dock_scroll);
                                            match panel_kind.as_str() {
                                                "todos" => {
                                                    body = body.child(TodoCard::todo_card_el(
                                                        &self.todo_items,
                                                        self.locale(),
                                                        th,
                                                    ));
                                                }
                                                "goal" => {
                                                    if self.goal_editing {
                                                        body = body.child(
                                                            self.settings_input_el(&self.goal_edit_in, th),
                                                        );
                                                        let btn_save = self.settings_btn(
                                                            "dock-goal-save",
                                                            t(self.locale(), "status.goalEditSave"),
                                                            th,
                                                            cx,
                                                            |this, cx| {
                                                                let raw = this.goal_edit_in.read(cx).value().to_string();
                                                                let Some(v) = valid_goal_objective(&raw) else {
                                                                    this.settings_error = Some(format!(
                                                                        "Goal must be non-empty and at most {GOAL_OBJECTIVE_MAX_LENGTH} characters"
                                                                    ));
                                                                    cx.notify();
                                                                    return;
                                                                };
                                                                this.goal_editing = false;
                                                                if let Some(id) = this.selected.clone() {
                                                                    let _ = this.cmd_tx.send(UiCmd::EditSessionGoal(
                                                                        id,
                                                                        v,
                                                                        this.goal_criterion.clone(),
                                                                    ));
                                                                }
                                                                cx.notify();
                                                            },
                                                        );
                                                        let btn_cancel_edit = self.settings_btn(
                                                            "dock-goal-edit-cancel",
                                                            t(self.locale(), "status.goalEditDiscard"),
                                                            th,
                                                            cx,
                                                            |this, cx| {
                                                                this.goal_editing = false;
                                                                cx.notify();
                                                            },
                                                        );
                                                        body = body.child(
                                                            div().flex().gap_1().child(btn_save).child(btn_cancel_edit),
                                                        );
                                                    } else {
                                                        let judge = self.goal_judge_line();
                                                        let judge_ref = judge.as_ref().map(|(s, r)| (s.as_str(), *r));
                                                        body = body.child(GoalPanel::goal_panel_body_el(
                                                            self.goal_text.as_deref(),
                                                            judge_ref,
                                                            th,
                                                        ));
                                                        if !self.goals.is_empty() {
                                                            let queue_items: Vec<String> = self
                                                                .goals
                                                                .iter()
                                                                .map(|g| g.objective.clone())
                                                                .collect();
                                                            body = body.child(
                                                                crate::apps::desktop::src::renderer::components::chat::goal_queue_manager_dialog::goal_queue_manager_dialog_el(
                                                                    &t(self.locale(), "status.goalLabel"),
                                                                    &queue_items,
                                                                    th,
                                                                ),
                                                            );
                                                        }
                                                    }
                                                }
                                                "plan" => {
                                                    body = body.child(PlanPanel::plan_panel_body_el(
                                                        plan_latest.as_deref(),
                                                        self.current_plan_mode(),
                                                        self.locale(),
                                                        th,
                                                    ));
                                                }
                                                "bash" => {
                                                    if use_task_table {
                                                        if shell_tasks.is_empty() {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "tasks.emptyTasks").to_string()),
                                                            );
                                                        }
                                                        for (ix, task) in shell_tasks.iter().enumerate() {
                                                            let task_id = task.task_id.clone();
                                                            let open_id = task.task_id.clone();
                                                            let stop_id = task.task_id.clone();
                                                            let detach_tool = task.parent_tool_call_id.clone();
                                                            let name = Self::task_name_of(task);
                                                            let meta = [
                                                                task.result_summary.clone(),
                                                                task.error.clone(),
                                                                task.state_reason.clone(),
                                                            ]
                                                            .into_iter()
                                                            .find(|s| !s.trim().is_empty())
                                                            .unwrap_or_default();
                                                            let state_label =
                                                                self.task_state_label(&task.state);
                                                            let duration =
                                                                self.task_duration_label(task);
                                                            let running = task.state == "running";
                                                            let cancelling = self
                                                                .pending_task_cancellations
                                                                .contains(&task.task_id);
                                                            let detaching = self
                                                                .pending_task_detachments
                                                                .contains(&task.task_id);
                                                            let is_open =
                                                                self.dock_task_open.as_deref()
                                                                    == Some(task.task_id.as_str());
                                                            let output_entry = self
                                                                .task_outputs
                                                                .get(&(
                                                                    dock_sid.clone(),
                                                                    "main".to_string(),
                                                                    task.task_id.clone(),
                                                                ))
                                                                .cloned();
                                                            let title_el = div()
                                                                .id(("dock-task-open", ix))
                                                                .flex_1()
                                                                .min_w_0()
                                                                .cursor_pointer()
                                                                .text_color(th.text)
                                                                .child(name.clone())
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        if this.dock_task_open.as_deref() == Some(open_id.as_str()) {
                                                                            this.set_dock_task_open(None);
                                                                        } else {
                                                                            this.set_dock_task_open(Some(open_id.clone()));
                                                                        }
                                                                        cx.notify();
                                                                    }),
                                                                )
                                                                .into_any_element();
                                                            let mut row = TasksPane::tasks_pane_row_el(
                                                                &state_label,
                                                                task.state == "failed" || task.state == "timed_out" || task.state == "lost",
                                                                title_el,
                                                                &meta,
                                                                &duration,
                                                                th,
                                                            );
                                                            if running && !task.detached && !detach_tool.is_empty() {
                                                                row = row.child(
                                                                    div()
                                                                        .id(("dock-task-detach", ix))
                                                                        .flex_none()
                                                                        .cursor_pointer()
                                                                        .px(px(6.))
                                                                        .py(px(2.))
                                                                        .rounded(px(6.))
                                                                        .border(px(1.))
                                                                        .border_color(th.line)
                                                                        .text_color(th.muted)
                                                                        .child(if detaching {
                                                                            "…".to_string()
                                                                        } else {
                                                                            t(self.locale(), "tasks.toBackground").to_string()
                                                                        })
                                                                        .on_mouse_down(
                                                                            MouseButton::Left,
                                                                            cx.listener(move |this, _ev, _w, cx| {
                                                                                cx.stop_propagation();
                                                                                this.detach_task(&detach_tool.clone());
                                                                                cx.notify();
                                                                            }),
                                                                        ),
                                                                );
                                                            }
                                                            if running {
                                                                row = row.child(
                                                                    div()
                                                                        .id(("dock-task-stop", ix))
                                                                        .flex_none()
                                                                        .cursor_pointer()
                                                                        .px(px(6.))
                                                                        .py(px(2.))
                                                                        .rounded(px(6.))
                                                                        .border(px(1.))
                                                                        .border_color(th.line)
                                                                        .text_color(th.muted)
                                                                        .child(if cancelling {
                                                                            "…".to_string()
                                                                        } else {
                                                                            t(self.locale(), "tasks.stop").to_string()
                                                                        })
                                                                        .on_mouse_down(
                                                                            MouseButton::Left,
                                                                            cx.listener(move |this, _ev, _w, cx| {
                                                                                cx.stop_propagation();
                                                                                if !this.pending_task_cancellations.contains(&stop_id) {
                                                                                    this.cancel_task(&stop_id.clone());
                                                                                }
                                                                                cx.notify();
                                                                            }),
                                                                        ),
                                                                );
                                                            }
                                                            body = body.child(row);
                                                            if is_open {
                                                                let out_text = match &output_entry {
                                                                    Some(TaskOutputEntry::Ready { text, .. }) =>if text.is_empty() {
                                                                        t(self.locale(), "tools.output.empty").to_string()
                                                                    } else {
                                                                        text.clone()
                                                                    },
                                                                    Some(TaskOutputEntry::Failed) => {
                                                                        t(self.locale(), "tools.output.unavailable").to_string()
                                                                    }
                                                                    _ => t(self.locale(), "tools.output.waiting").to_string(),
                                                                };
                                                                let browser_tasks: Vec<crate::packages::app_core::src::api::types::SessionTask> =
                                                                    shell_tasks
                                                                        .iter()
                                                                        .map(|tk| crate::packages::app_core::src::api::types::SessionTask {
                                                                            taskId: tk.task_id.clone(),
                                                                            kind: tk.kind.clone(),
                                                                            state: tk.state.clone(),
                                                                            phase: tk.phase.clone(),
                                                                            detached: tk.detached,
                                                                            description: tk.description.clone(),
                                                                            agentId: tk.child_agent_id.clone(),
                                                                            parentToolCallId: tk.parent_tool_call_id.clone(),
                                                                            swarmIndex: tk.swarm_index.unwrap_or(0) as f64,
                                                                            command: tk.command.clone(),
                                                                            startedAt: tk.started_at.clone(),
                                                                            endedAt: tk.ended_at.clone(),
                                                                            resultSummary: tk.result_summary.clone(),
                                                                            stateReason: tk.state_reason.clone(),
                                                                            model: tk.model.clone(),
                                                                            thinkingEffort: tk.thinking.clone(),
                                                                        })
                                                                        .collect();
                                                                if !task.command.is_empty() {
                                                                    body = body.child(
                                                                        crate::packages::app_components::src::composer::shell_command_dialog::shell_command_dialog_el(
                                                                            &crate::packages::app_components::src::composer::shell_command_dialog::Props {
                                                                                open: true,
                                                                                command: task.command.clone(),
                                                                                status: task.state.clone(),
                                                                                stdout: out_text.clone(),
                                                                                stderr: task.error.clone(),
                                                                                isError: task.state == "failed",
                                                                                backgrounded: task.detached,
                                                                                error: (!task.error.is_empty()).then(|| task.error.clone()),
                                                                            },
                                                                            th,
                                                                        ),
                                                                    );
                                                                }
                                                                body = body
                                                                    .child(
                                                                        crate::packages::app_components::src::dialogs::TasksBrowserDialog::tasks_browser_dialog_el(
                                                                            &browser_tasks,
                                                                            Some(task.task_id.as_str()),
                                                                            th,
                                                                        ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(11.))
                                                                            .text_color(th.muted)
                                                                            .child(out_text),
                                                                    );
                                                            }
                                                            let _ = task_id;
                                                        }
                                                    } else {
                                                        if bash_rows.is_empty() {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.muted).child("暂无 Bash 任务"),
                                                            );
                                                        }
                                                        for (label, status) in &bash_rows {
                                                            body = body.child(
                                                                div()
                                                                    .flex()
                                                                    .gap_2()
                                                                    .text_size(px(12.))
                                                                    .child(
                                                                        div().flex_1().min_w_0().text_color(th.text).child(label.clone()),
                                                                    )
                                                                    .child(
                                                                        div().flex_none().text_color(th.muted).child(status.clone()),
                                                                    ),
                                                            );
                                                        }
                                                    }
                                                }
                                                _ => {
                                                    if use_task_table {
                                                        if subagent_tasks.is_empty() {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "tasks.emptyTasks").to_string()),
                                                            );
                                                        }
                                                        for (ix, task) in subagent_tasks.iter().enumerate() {
                                                            let num = task
                                                                .swarm_index
                                                                .map(|s| s + 1)
                                                                .unwrap_or((ix + 1) as i64);
                                                            let name = Self::task_name_of(task);
                                                            let meta = [
                                                                task.result_summary.clone(),
                                                                task.error.clone(),
                                                                task.state_reason.clone(),
                                                            ]
                                                            .into_iter()
                                                            .find(|s| !s.trim().is_empty())
                                                            .unwrap_or_default();
                                                            let index_label = SubagentGrid::num(
                                                                task.swarm_index.map(|s| s.max(0) as usize),
                                                                ix,
                                                            );
                                                            let model_effort = SubagentGrid::model_effort_label(
                                                                (!task.model.trim().is_empty()).then_some(task.model.as_str()),
                                                                (!task.thinking.trim().is_empty()).then_some(task.thinking.as_str()),
                                                            );
                                                            let state_label =
                                                                self.task_state_label(&task.state);
                                                            let duration =
                                                                self.task_duration_label(task);
                                                            let running = task.state == "running";
                                                            let cancelling = self
                                                                .pending_task_cancellations
                                                                .contains(&task.task_id);
                                                            let detaching = self
                                                                .pending_task_detachments
                                                                .contains(&task.task_id);
                                                            let child_agent = task.child_agent_id.clone();
                                                            let stop_id = task.task_id.clone();
                                                            let detach_tool = task.parent_tool_call_id.clone();
                                                            let title_el = div()
                                                                .id(("dock-subagent-open", ix))
                                                                .flex_1()
                                                                .min_w_0()
                                                                .cursor_pointer()
                                                                .text_color(th.text)
                                                                .child(name.clone())
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        if !child_agent.is_empty() {
                                                                            this.agent_panel_id = Some(child_agent.clone());
                                                                            this.panel_page = PanelPage::AgentPanel;
                                                                            this.panel_open = true;
                                                                        }
                                                                        cx.notify();
                                                                    }),
                                                                )
                                                                .into_any_element();
                                                            let mut row = SubagentGrid::subagent_grid_row_el(
                                                                index_label,
                                                                title_el,
                                                                &meta,
                                                                model_effort,
                                                                &state_label,
                                                                &duration,
                                                                th,
                                                            );
                                                            if running && !task.detached && !detach_tool.is_empty() {
                                                                row = row.child(
                                                                    div()
                                                                        .id(("dock-subagent-detach", ix))
                                                                        .flex_none()
                                                                        .cursor_pointer()
                                                                        .px(px(6.))
                                                                        .py(px(2.))
                                                                        .rounded(px(6.))
                                                                        .border(px(1.))
                                                                        .border_color(th.line)
                                                                        .text_color(th.muted)
                                                                        .child(if detaching {
                                                                            "…".to_string()
                                                                        } else {
                                                                            t(self.locale(), "tasks.toBackground").to_string()
                                                                        })
                                                                        .on_mouse_down(
                                                                            MouseButton::Left,
                                                                            cx.listener(move |this, _ev, _w, cx| {
                                                                                cx.stop_propagation();
                                                                                this.detach_task(&detach_tool.clone());
                                                                                cx.notify();
                                                                            }),
                                                                        ),
                                                                );
                                                            }
                                                            if running {
                                                                row = row.child(
                                                                    div()
                                                                        .id(("dock-subagent-stop", ix))
                                                                        .flex_none()
                                                                        .cursor_pointer()
                                                                        .px(px(6.))
                                                                        .py(px(2.))
                                                                        .rounded(px(6.))
                                                                        .border(px(1.))
                                                                        .border_color(th.line)
                                                                        .text_color(th.muted)
                                                                        .child(if cancelling {
                                                                            "…".to_string()
                                                                        } else {
                                                                            t(self.locale(), "tasks.stop").to_string()
                                                                        })
                                                                        .on_mouse_down(
                                                                            MouseButton::Left,
                                                                            cx.listener(move |this, _ev, _w, cx| {
                                                                                cx.stop_propagation();
                                                                                if !this.pending_task_cancellations.contains(&stop_id) {
                                                                                    this.cancel_task(&stop_id.clone());
                                                                                }
                                                                                cx.notify();
                                                                            }),
                                                                        ),
                                                                );
                                                            }
                                                            body = body.child(row);
                                                        }
                                                    } else {
                                                        if subagent_rows.is_empty() {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.muted).child("暂无子智能体"),
                                                            );
                                                        }
                                                        for name in &subagent_rows {
                                                            let stext = self
                                                                .agent_views
                                                                .get(name)
                                                                .and_then(|v| v.get("status"))
                                                                .and_then(Value::as_str)
                                                                .unwrap_or("")
                                                                .to_string();
                                                            body = body.child(
                                                                div()
                                                                    .flex()
                                                                    .gap_2()
                                                                    .text_size(px(12.))
                                                                    .child(
                                                                        div().flex_1().min_w_0().text_color(th.text).child(name.clone()),
                                                                    )
                                                                    .child(
                                                                        div().flex_none().text_color(th.muted).child(stext),
                                                                    ),
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                            panel = panel.child(body);
                                            out = out.child(panel);
                                        }
                                        // Pills bar
                                        let mut bar = div()
                                            .w_full()
                                            .px(px(32.))
                                            .pt(px(4.))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .flex_wrap()
                                            .gap(px(4.));
                                        let pill = |out: gpui_kit::Div, kind: &str, label: String, active: bool| {
                                            let kind_owned = kind.to_string();
                                            let pill_id = match kind_owned.as_str() {
                                                "goal" => "dock-pill-goal",
                                                "plan" => "dock-pill-plan",
                                                "bash" => "dock-pill-bash",
                                                "subagent" => "dock-pill-subagent",
                                                _ => "dock-pill-todos",
                                            };
                                            out.child(
                                                WorkPill::work_pill_el(pill_id, label, active, th)
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _ev, _w, cx| {
                                                            cx.stop_propagation();
                                                            if this.dock_panel.as_deref() == Some(kind_owned.as_str()) {
                                                                this.set_dock_task_open(None); this.dock_panel = None;
                                                            } else {
                                                                this.dock_panel = Some(kind_owned.clone());
                                                            }
                                                            this.goal_editing = false;
                                                            this.dock_goal_confirm = false;
                                                            cx.notify();
                                                        }),
                                                    ),
                                            )
                                        };
                                        if self.goal_text.is_some() || self.goal_status.is_some() {
                                            let st_label = match self.goal_status.as_deref() {
                                                Some("active") => t(self.locale(), "status.goalStatusActive"),
                                                Some("paused") => t(self.locale(), "status.goalStatusPaused"),
                                                Some("blocked") => t(self.locale(), "status.goalStatusBlocked"),
                                                Some("complete") => t(self.locale(), "status.goalStatusComplete"),
                                                _ => "",
                                            };
                                            let goal_base = t(self.locale(), "status.goalLabel");
                                            let label = if st_label.is_empty() {
                                                goal_base.to_string()
                                            } else {
                                                format!("{goal_base} · {st_label}")
                                            };
                                            bar = pill(bar, "goal", label, self.dock_panel.as_deref() == Some("goal"));
                                        }
                                        if plan_visible {
                                            bar = pill(bar, "plan", t(self.locale(), "status.planLabel").to_string(), self.dock_panel.as_deref() == Some("plan"));
                                        }
                                        if !bash_rows.is_empty() || !shell_tasks.is_empty() {
                                            let running_count = if use_task_table {
                                                task_bash_running
                                            } else {
                                                bash_running
                                            };
                                            let label = if running_count > 0 {
                                                format!(
                                                    "{} · {running_count} {}",
                                                    bash_pill_title,
                                                    t(self.locale(), "tasks.running")
                                                )
                                            } else {
                                                bash_pill_title.clone()
                                            };
                                            bar = pill(bar, "bash", label, self.dock_panel.as_deref() == Some("bash"));
                                        }
                                        if !subagent_rows.is_empty() || !subagent_tasks.is_empty() {
                                            let label = if use_task_table {
                                                if task_subagent_running > 0 {
                                                    format!(
                                                        "{} {task_subagent_running} {}",
                                                        t(self.locale(), "tasks.dockSubagent"),
                                                        t(self.locale(), "tasks.running")
                                                    )
                                                } else {
                                                    t(self.locale(), "tasks.dockSubagent").to_string()
                                                }
                                            } else {
                                                t(self.locale(), "tasks.dockSubagent").to_string()
                                            };
                                            bar = pill(bar, "subagent", label, self.dock_panel.as_deref() == Some("subagent"));
                                        }
                                        if !self.todo_items.is_empty() {
                                            let done = self
                                                .todo_items
                                                .iter()
                                                .filter(|(_, s)| matches!(s.as_str(), "completed" | "done"))
                                                .count();
                                            let label = tr_fmt_named(
                                                self.locale(),
                                                "待办 {done}/{total}",
                                                &[
                                                    ("done", done.to_string()),
                                                    ("total", self.todo_items.len().to_string()),
                                                ],
                                            );
                                            bar = pill(bar, "todos", label, self.dock_panel.as_deref() == Some("todos"));
                                        }
                                        let dock_el = crate::apps::desktop::src::renderer::components::chat::ChatDock::chat_dock_el(
                                            vec![bar.into_any_element()],
                                            None,
                                            th,
                                        );
                                        out.child(dock_el)
                                    },
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .px(px(24.))
                                        .pt(px(4.))
                                        .pb(px(16.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .when(self.is_running || self.ctx_max > 0, |col| {
                                            let pct = if self.ctx_max > 0 {
                                                ((self.ctx_tokens as f64 / self.ctx_max as f64) * 100.0).round() as i64
                                            } else {
                                                0
                                            };
                                            col.child(
                                                div()
                                                    .h(px(28.))
                                                    .px(px(4.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .text_size(px(12.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.))
                                                            .when(self.is_running, |r| {
                                                                r.child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(2.))
                                                                        .h(px(14.))
                                                                        .px(px(2.))
                                                                        .child(div().w(px(2.5)).h(px(9.)).rounded(px(2.)).bg(th.accent))
                                                                        .child(div().w(px(2.5)).h(px(13.)).rounded(px(2.)).bg(th.accent))
                                                                        .child(div().w(px(2.5)).h(px(10.)).rounded(px(2.)).bg(th.accent))
                                                                        .child(div().w(px(2.5)).h(px(6.)).rounded(px(2.)).bg(th.accent)),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_color(th.accent)
                                                                        .font_weight(FontWeight::MEDIUM)
                                                                        .child("正在运行…"),
                                                                )
                                                            })
                                                            .when(!self.is_running, |r| {
                                                                r.child(
                                                                    div()
                                                                        .text_color(th.faint)
                                                                        .child("就绪"),
                                                                )
                                                            }),
                                                    )
                                                    .when(self.ctx_max > 0, |r| {
                                                        r.child(
                                                            div()
                                                                .id("dock-under-ctx")
                                                                .px(px(6.))
                                                                .py(px(2.))
                                                                .rounded(px(6.))
                                                                .cursor_pointer()
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover).text_color(th.accent))
                                                                .child(format!("◔ 上下文 {pct}%"))
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.open_context_panel(cx);
                                                                    }),
                                                                ),
                                                        )
                                                    }),
                                            )
                                        })
                                        .child(composer_card),
                                ),
                        ),
                )
                .into_any_element()
        };
        content_main
    }

    pub fn sort_bash_panel_tasks(
        tasks: &[crate::packages::app_core::src::client::types::TaskItem],
    ) -> Vec<crate::packages::app_core::src::client::types::TaskItem> {
        crate::apps::desktop::src::renderer::lib::bashTaskOrder::sort_bash_tasks(tasks)
    }

    pub fn clean_turn_retry_error(
        raw: Option<&str>,
        status_code: Option<i64>,
    ) -> String {
        crate::packages::app_components::src::chat::retry_presentation::clean_retry_error_message(
            raw,
            status_code,
        )
    }

    pub fn settled_steer_turns(
        session_id: Option<&str>,
    ) -> std::collections::BTreeSet<String> {
        let fallback = session_id
            .map(crate::packages::app_components::src::chat::steerContinuationState::session_set)
            .unwrap_or_default();
        crate::packages::app_components::src::chat::steerContinuationState::settled_steer_turn_ids_for(
            session_id,
            fallback,
            None,
        )
    }

    pub fn resolve_chat_cwd_path(
        cwd: &str,
        raw: &str,
    ) -> Option<crate::packages::app_components::src::chat::turnFilePathIndex::FilePathResolution> {
        let resolver = crate::packages::app_components::src::chat::turnFilePathIndex::create_cwd_assumed_resolver(cwd);
        resolver(raw)
    }

    pub fn compute_turn_diff_lines(
        before: &str,
        after: &str,
        limit: usize,
    ) -> crate::packages::app_components::src::chat::turnDiff_worker::TurnDiffResult {
        crate::packages::app_components::src::chat::turnDiff_worker::handle_turn_diff_message(
            before,
            after,
            &|b, a, lim| {
                let rows = crate::packages::app_core::src::client::parse_diff::diff_lines(b, a);
                if rows.len() > lim {
                    return Err("too-large".to_string());
                }
                Ok(rows
                    .into_iter()
                    .map(|(kind, line)| {
                        let prefix = match kind {
                            1 => "-",
                            2 => "+",
                            _ => " ",
                        };
                        format!("{prefix}{line}")
                    })
                    .collect())
            },
            limit,
        )
    }
}

pub const CHAT_PANE_SELECTION_CHANGE_DEBOUNCE_MS: u64 = 250;
pub const CHAT_PANE_UNDO_FALLBACK_MS: u64 = 2500;
pub const CHAT_PANE_USER_TEXT_CLAMP_LINES: usize = 10;
pub const CHAT_PANE_TURN_FILE_STATS_LIMIT: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPanePointerPos {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneSelectionAnchor {
    pub quote: String,
    pub x: f64,
    pub y: f64,
    pub bottom: f64,
    pub px: Option<f64>,
    pub py: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatPaneSelectionAction {
    pub action: String,
    pub quote: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatPaneAttachment {
    pub kind: String,
    pub file_id: Option<String>,
    pub session_id: Option<String>,
    pub url: String,
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<u64>,
    pub media_ordinal: Option<usize>,
    pub purpose: Option<String>,
    pub att_id: Option<String>,
    pub thumbnail_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneBrowserRef {
    pub id: String,
    pub capture_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneBrowserCapture {
    pub id: String,
    pub screenshot_attachment_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneComposerSnapshot {
    pub plain_text: String,
    pub inline_att_ids: Vec<String>,
    pub attachments: Vec<ChatPaneAttachment>,
    pub browser_references: Vec<ChatPaneBrowserRef>,
    pub browser_captures: Vec<ChatPaneBrowserCapture>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneCompactionError {
    pub code: String,
    pub message: String,
    pub status_code: Option<u16>,
    pub request_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneCompactionMeta {
    pub trigger: Option<String>,
    pub tokens_before: Option<i64>,
    pub tokens_after: Option<i64>,
    pub error: Option<ChatPaneCompactionError>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneToolRecord {
    pub id: String,
    pub name: String,
    pub status: String,
    pub file_paths: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneBlock {
    pub kind: String,
    pub source_index: usize,
    pub text: String,
    pub tool: Option<ChatPaneToolRecord>,
    pub items: Vec<ChatPaneBlock>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneSkillActivation {
    pub name: String,
    pub path: Option<String>,
    pub args: Option<String>,
    pub has_pill: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPanePluginCommand {
    pub plugin_id: String,
    pub command_name: String,
    pub args: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneTurn {
    pub id: String,
    pub session_id: Option<String>,
    pub role: String,
    pub text: String,
    pub thinking: Option<String>,
    pub daemon_turn_id: Option<i64>,
    pub daemon_turn_state: Option<String>,
    pub daemon_turn_continuation: Option<String>,
    pub fork_turn_index: Option<usize>,
    pub undo_turn_id: Option<String>,
    pub steered: bool,
    pub steer_phase: Option<String>,
    pub created_at: Option<String>,
    pub ended_at: Option<String>,
    pub duration_ms: Option<u64>,
    pub attachments: Vec<ChatPaneAttachment>,
    pub inline_attachments: Vec<ChatPaneAttachment>,
    pub tools: Vec<ChatPaneToolRecord>,
    pub blocks: Vec<ChatPaneBlock>,
    pub snapshot: Option<ChatPaneComposerSnapshot>,
    pub compaction: Option<ChatPaneCompactionMeta>,
    pub skill_activation: Option<ChatPaneSkillActivation>,
    pub skill_activations: Vec<ChatPaneSkillActivation>,
    pub plugin_command: Option<ChatPanePluginCommand>,
    pub has_parked_interaction: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneQueuedItem {
    pub id: String,
    pub source: String,
    pub text: String,
    pub attachments: Vec<ChatPaneAttachment>,
    pub snapshot_json: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneFold {
    pub folded: Vec<ChatPaneBlock>,
    pub visible: Vec<ChatPaneBlock>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneDragOver {
    pub id: String,
    pub after: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneRatingView {
    pub appearance_id: String,
    pub phase: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneToolMedia {
    pub kind: String,
    pub url: String,
    pub name: Option<String>,
    pub media_type: Option<String>,
    pub size: Option<u64>,
    pub file_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneOpenMediaRequest {
    pub url: String,
    pub images: Vec<ChatPaneToolMedia>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneTurnResolvers {
    pub key: String,
    pub file_paths: Vec<String>,
    pub cwd: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatPaneProps {
    pub turns: Vec<ChatPaneTurn>,
    pub session_id: Option<String>,
    pub active_session_id: Option<String>,
    pub cwd: String,
    pub fork_enabled: bool,
    pub fork_pending: bool,
    pub turn_active: bool,
    pub working: bool,
    pub session_loading: bool,
    pub has_more_messages: bool,
    pub loading_more: bool,
    pub loading_more_error: bool,
    pub is_following: bool,
    pub read_only: bool,
    pub undoable: bool,
    pub selection_actions: bool,
    pub selection_quote_enabled: bool,
    pub inspector: bool,
    pub turn_folding: bool,
    pub activity_run_folding: bool,
    pub notify_user_enabled: bool,
    pub queued: Vec<ChatPaneQueuedItem>,
    pub queue_busy: bool,
    pub pending_approval_tool_ids: HashSet<String>,
    pub pending_question_tool_ids: HashSet<String>,
    pub skills: Vec<(String, String)>,
    pub panel_has_open_compaction: bool,
    pub browser_reference_host_available: bool,
    pub hover_none_media: bool,
}

pub trait ChatPaneHost {
    fn translate(&self, key: &str) -> String {
        key.to_string()
    }
    fn format_tokens_label(&self, tokens: i64) -> String {
        crate::packages::app_core::src::lib::formatTokens::formatTokens(tokens)
    }
    fn format_message_time(&self, iso_stamp: &str, yesterday_label: &str) -> String {
        let _ = yesterday_label;
        iso_stamp.to_string()
    }
    fn format_provider_error(&self, message: &str) -> String {
        message.to_string()
    }
    fn confirm_undo(&mut self, _title: &str, _message: &str) -> bool {
        true
    }
    fn copy_text(&mut self, _text: &str, _flavor: Option<&str>) -> bool {
        true
    }
    fn emit_load_older_messages(&mut self) {}
    fn emit_fork_turn(&mut self, _turn_index: usize) {}
    fn emit_open_media(&mut self, _payload: ChatPaneOpenMediaRequest) {}
    fn emit_copy_conversation_copied(&mut self) {}
    fn emit_edit_message(&mut self, _turn_id: String, _text: String, _attachments: Vec<ChatPaneAttachment>) {}
    fn emit_queue_action(&mut self, _id: &str, _action: &str) {}
    fn emit_quote_action(&mut self, _payload: ChatPaneSelectionAction) {}
    fn detach_task(&mut self, _tool_call_id: &str) {}
    fn reorder_queue(&mut self, _from_id: &str, _before_id: Option<&str>) {}
    fn is_compaction_open(&self, _turn_id: &str) -> bool {
        false
    }
    fn notify_warning(&mut self, _title: &str) {}
    fn open_file_context_menu(&mut self, _cwd: &str, _x: f64, _y: f64) -> bool {
        false
    }
    fn table_selection_at(&self, _target_is_table: bool) -> Option<String> {
        None
    }
    fn show_table_selection_menu(&mut self, _x: f64, _y: f64) {}
    fn current_selection_anchor(&self) -> Option<ChatPaneSelectionAnchor> {
        None
    }
    fn current_selection_text(&self) -> Option<String> {
        None
    }
    fn selection_owned_by_root(&self) -> bool {
        false
    }
    fn selection_hit_by_pointer(&self, _x: f64, _y: f64) -> bool {
        false
    }
    fn clear_window_selection(&mut self) {}
    fn trigger_selection_context_menu(&mut self, _text: &str) {}
    fn pin_scroll(&mut self, _turn_id: &str) {}
    fn resolve_image_url(&self, raw: &str) -> String {
        raw.to_string()
    }
    fn observe_transcript_aux(&mut self, _id: &str, _present: bool) {}
    fn reveal_history_turn(&mut self, _id: &str) -> Option<String> {
        Some(_id.to_string())
    }
    fn rating_view(&self, _session_id: &str) -> Option<ChatPaneRatingView> {
        None
    }
    fn rating_shown(&mut self, _session_id: &str, _appearance_id: &str) {}
    fn rating_select(&mut self, _session_id: &str, _appearance_id: &str, _response: Value) {}
    fn rating_undo(&mut self, _session_id: &str, _appearance_id: &str) {}
    fn open_browser_reference_details(&mut self, _reference: &ChatPaneBrowserRef, _capture: &ChatPaneBrowserCapture, _thumbnail: Option<&str>, _read_only: bool) {}
    fn edit_browser_reference(&mut self, _reference: &ChatPaneBrowserRef, _capture: &ChatPaneBrowserCapture, _thumbnail: Option<&str>, _read_only: bool) -> bool {
        false
    }
    fn locate_browser_capture(&mut self, _capture: &ChatPaneBrowserCapture) -> bool {
        true
    }
}

#[derive(Default)]
pub struct DesktopChatPaneHost {
    pub last_copied: Option<String>,
    pub warnings: Vec<String>,
    pub pinned_turn: Option<String>,
}

impl ChatPaneHost for DesktopChatPaneHost {
    fn translate(&self, key: &str) -> String {
        let locale = crate::apps::desktop::src::main::app::ui_state::initial_locale();
        let app_locale = match locale.as_str() {
            "zh-CN" | "zh" => crate::packages::app_i18n::src::i18n::Locale::Zh,
            _ => crate::packages::app_i18n::src::i18n::Locale::En,
        };
        crate::packages::app_i18n::src::i18n::t(app_locale, key).to_string()
    }
    fn copy_text(&mut self, text: &str, _flavor: Option<&str>) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn notify_warning(&mut self, title: &str) {
        self.warnings.push(title.to_string());
    }
    fn pin_scroll(&mut self, turn_id: &str) {
        self.pinned_turn = Some(turn_id.to_string());
    }
}

pub struct ChatPaneController {
    pub props: ChatPaneProps,
    pub top_sentinel_observed: bool,
    pub top_sentinel_scroll_root: Option<String>,
    pub local_settled_steer_turn_ids: HashSet<String>,
    pub retry_countdown_active: bool,
    pub retry_deadline_ms: Option<u64>,
    pub selection_bubble: Option<ChatPaneSelectionAnchor>,
    pub selection_keyboard: bool,
    pub selection_pointer_down: bool,
    pub selection_dismissed: bool,
    pub selection_change_timer_active: bool,
    pub drag_from: Option<ChatPaneQueuedItem>,
    pub drag_over: Option<ChatPaneDragOver>,
    pub queue_snapshot_cache: HashMap<String, Option<ChatPaneComposerSnapshot>>,
    pub turn_resolver_signatures: HashMap<String, String>,
    pub turn_resolver_cache: HashMap<String, ChatPaneTurnResolvers>,
    pub assistant_run_cache: HashMap<String, Vec<ChatPaneTurn>>,
    pub transcript_aux_bindings: HashMap<String, bool>,
    pub copied_turn: Option<String>,
    pub copied_conversation: bool,
    pub undoing_turn_id: Option<String>,
    pub undo_fallback_active: bool,
    pub clampable_user_turns: HashSet<String>,
    pub expanded_user_turns: HashSet<String>,
    pub user_text_els: HashMap<String, String>,
    pub media_lightbox: Option<ChatPaneToolMedia>,
    pub media_lightbox_index: Option<usize>,
}

impl ChatPaneController {
    pub fn new(props: ChatPaneProps) -> Self {
        Self {
            props,
            top_sentinel_observed: false,
            top_sentinel_scroll_root: None,
            local_settled_steer_turn_ids: HashSet::new(),
            retry_countdown_active: false,
            retry_deadline_ms: None,
            selection_bubble: None,
            selection_keyboard: false,
            selection_pointer_down: false,
            selection_dismissed: false,
            selection_change_timer_active: false,
            drag_from: None,
            drag_over: None,
            queue_snapshot_cache: HashMap::new(),
            turn_resolver_signatures: HashMap::new(),
            turn_resolver_cache: HashMap::new(),
            assistant_run_cache: HashMap::new(),
            transcript_aux_bindings: HashMap::new(),
            copied_turn: None,
            copied_conversation: false,
            undoing_turn_id: None,
            undo_fallback_active: false,
            clampable_user_turns: HashSet::new(),
            expanded_user_turns: HashSet::new(),
            user_text_els: HashMap::new(),
            media_lightbox: None,
            media_lightbox_index: None,
        }
    }

    fn streaming_turn_id(&self) -> Option<&str> {
        if !self.props.turn_active || self.props.turns.is_empty() {
            return None;
        }
        let last = self.props.turns.last()?;
        if last.role == "assistant" && !Self::turn_state_settled(last.daemon_turn_state.as_deref()) {
            Some(last.id.as_str())
        } else {
            None
        }
    }

    fn turn_has_output_inner(turn: &ChatPaneTurn) -> bool {
        if !turn.text.trim().is_empty() {
            return true;
        }
        if turn.thinking.as_deref().map(|t| !t.trim().is_empty()).unwrap_or(false) {
            return true;
        }
        if !turn.tools.is_empty() {
            return true;
        }
        turn.blocks.iter().any(|b| {
            !b.text.trim().is_empty() || b.tool.is_some() || !b.items.is_empty()
        })
    }

    fn turn_visible_final_text_inner(turn: &ChatPaneTurn) -> String {
        for block in turn.blocks.iter().rev() {
            if block.kind == "text" && !block.text.trim().is_empty() {
                return block.text.clone();
            }
        }
        if !turn.text.trim().is_empty() {
            return turn.text.clone();
        }
        String::new()
    }

    fn assistant_groups(&self) -> Vec<(String, Vec<&ChatPaneTurn>)> {
        let mut order: Vec<String> = Vec::new();
        let mut map: HashMap<String, Vec<&ChatPaneTurn>> = HashMap::new();
        for turn in &self.props.turns {
            if turn.role != "assistant" {
                continue;
            }
            let key = match turn.daemon_turn_id {
                Some(id) => format!("d{id}"),
                None => turn.id.clone(),
            };
            if !map.contains_key(&key) {
                order.push(key.clone());
            }
            map.entry(key).or_default().push(turn);
        }
        order.into_iter().filter_map(|k| map.remove(&k).map(|v| (k, v))).collect()
    }

    // 1. historyScrollRoot
    pub fn history_scroll_root(&self, ancestors: &[(&str, &str)]) -> Option<String> {
        for (id, overflow_y) in ancestors {
            if *overflow_y == "auto" || *overflow_y == "scroll" {
                return Some((*id).to_string());
            }
        }
        None
    }

    // 2. observeTopSentinel
    pub fn observe_top_sentinel(&mut self, host: &mut dyn ChatPaneHost, ancestors: &[(&str, &str)], is_intersecting: bool) {
        self.top_sentinel_scroll_root = self.history_scroll_root(ancestors);
        self.top_sentinel_observed = true;
        if is_intersecting
            && self.props.has_more_messages
            && !self.props.loading_more
            && !self.props.loading_more_error
            && !self.props.session_loading
            && !self.props.is_following
        {
            host.emit_load_older_messages();
        }
    }

    // 3. turnStateSettled
    pub fn turn_state_settled(state: Option<&str>) -> bool {
        matches!(state, Some("completed") | Some("failed") | Some("cancelled"))
    }

    // 4. groupSettled
    pub fn group_settled(&self, group: &[ChatPaneTurn]) -> bool {
        if let Some(state) = group.last().and_then(|t| t.daemon_turn_state.as_deref()) {
            return Self::turn_state_settled(Some(state));
        }
        if let Some(streaming_id) = self.streaming_turn_id() {
            if group.iter().any(|t| t.id == streaming_id) {
                return false;
            }
        }
        if !self.props.working {
            return true;
        }
        let groups = self.assistant_groups();
        let last_ids: Vec<&str> = groups
            .last()
            .map(|(_, g)| g.iter().map(|t| t.id.as_str()).collect())
            .unwrap_or_default();
        let group_ids: Vec<&str> = group.iter().map(|t| t.id.as_str()).collect();
        last_ids != group_ids
    }

    // 5. chainSettled
    pub fn chain_settled(&self, chain: &[Vec<ChatPaneTurn>]) -> bool {
        let Some(tail) = chain.last() else {
            return false;
        };
        if tail.last().and_then(|t| t.daemon_turn_continuation.as_deref()) == Some("turn") {
            return false;
        }
        self.group_settled(tail)
    }

    // 6. forkEntryAvailable
    pub fn fork_entry_available(&self, turn: &ChatPaneTurn) -> bool {
        if !self.props.fork_enabled
            || self.props.read_only
            || self.props.inspector
            || turn.daemon_turn_id.is_none()
            || turn.fork_turn_index.is_none()
        {
            return false;
        }
        if turn.daemon_turn_continuation.as_deref() == Some("turn") {
            return false;
        }
        let key = format!("d{}", turn.daemon_turn_id.unwrap_or_default());
        let groups = self.assistant_groups();
        let Some((_, group)) = groups.iter().find(|(k, _)| k == &key) else {
            return false;
        };
        if group.last().map(|t| t.id.as_str()) != Some(turn.id.as_str()) {
            return false;
        }
        let owned: Vec<ChatPaneTurn> = group.iter().map(|t| (*t).clone()).collect();
        self.group_settled(&owned)
    }

    // 7. forkAssistantRun
    pub fn fork_assistant_run(&self, host: &mut dyn ChatPaneHost, turn: &ChatPaneTurn) -> bool {
        if self.props.fork_pending || !self.fork_entry_available(turn) {
            return false;
        }
        let Some(turn_index) = turn.fork_turn_index else {
            return false;
        };
        host.emit_fork_turn(turn_index);
        true
    }

    // 8. liveTurnKey
    pub fn live_turn_key(&self, turn_id: i64) -> String {
        format!("{}:{}", self.props.session_id.as_deref().unwrap_or(""), turn_id)
    }

    // 9. ratingShown
    pub fn rating_shown(&self, host: &mut dyn ChatPaneHost, appearance_id: &str) {
        let Some(session_id) = self.props.session_id.as_deref() else {
            return;
        };
        if session_id.is_empty() {
            return;
        }
        host.rating_shown(session_id, appearance_id);
    }

    // 10. selectRating
    pub fn select_rating(&self, host: &mut dyn ChatPaneHost, response: Value) {
        let Some(session_id) = self.props.session_id.as_deref() else {
            return;
        };
        if session_id.is_empty() || self.props.inspector {
            return;
        }
        let Some(view) = host.rating_view(session_id).filter(|v| v.phase != "closed") else {
            return;
        };
        host.rating_select(session_id, &view.appearance_id, response);
    }

    // 11. undoRating
    pub fn undo_rating(&self, host: &mut dyn ChatPaneHost) {
        let Some(session_id) = self.props.session_id.as_deref() else {
            return;
        };
        if session_id.is_empty() || self.props.inspector {
            return;
        }
        let Some(view) = host.rating_view(session_id).filter(|v| v.phase != "closed") else {
            return;
        };
        host.rating_undo(session_id, &view.appearance_id);
    }

    // 12. hasFollowingAssistantOutput
    pub fn has_following_assistant_output(&self, index: usize) -> bool {
        if index + 1 >= self.props.turns.len() {
            return false;
        }
        self.props.turns[index + 1..]
            .iter()
            .any(|turn| turn.role == "assistant" && Self::turn_has_output_inner(turn))
    }

    // 13. isSteerSettled
    pub fn is_steer_settled(&self, turn_id: &str) -> bool {
        self.local_settled_steer_turn_ids.contains(turn_id)
    }

    // 14. steerContinuationStarted
    pub fn steer_continuation_started(&self, index: usize) -> bool {
        let Some(turn) = self.props.turns.get(index) else {
            return false;
        };
        if self.is_steer_settled(&turn.id) {
            return true;
        }
        self.has_following_assistant_output(index)
    }

    // 15. steerReceiptPhase
    pub fn steer_receipt_phase(&self, turn: &ChatPaneTurn) -> Option<String> {
        if turn.role != "user" || !turn.steered {
            return None;
        }
        let phase = turn.steer_phase.as_deref()?;
        if phase != "injected" {
            return Some(phase.to_string());
        }
        if self.is_steer_settled(&turn.id) {
            return None;
        }
        let idx = self.props.turns.iter().position(|t| t.id == turn.id)?;
        if self.steer_continuation_started(idx) {
            None
        } else {
            Some("injected".to_string())
        }
    }

    // 16. steerReceiptText
    pub fn steer_receipt_text(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        let Some(phase) = self.steer_receipt_phase(turn) else {
            return String::new();
        };
        if phase == "injected" {
            host.translate("conversation.steerRead")
        } else {
            host.translate("conversation.steerUnread")
        }
    }

    // 17. steerReceiptTooltip
    pub fn steer_receipt_tooltip(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        let phase = self.steer_receipt_phase(turn);
        if phase.as_deref() == Some("injected") {
            host.translate("conversation.steerInjectedTooltip")
        } else {
            host.translate("conversation.steerWaitingTooltip")
        }
    }

    // 18. clearRetryCountdown
    pub fn clear_retry_countdown(&mut self) {
        self.retry_countdown_active = false;
        self.retry_deadline_ms = None;
    }

    // 19. onOpenMedia
    pub fn on_open_media(&self, host: &mut dyn ChatPaneHost, mut payload: ChatPaneOpenMediaRequest) {
        if payload.images.is_empty() {
            payload.images = self
                .props
                .turns
                .iter()
                .flat_map(|t| self.media_attachments(t))
                .filter(|a| a.kind == "image")
                .map(|a| self.rail_media(&a))
                .collect();
        }
        host.emit_open_media(payload);
    }

    // 20. onDetach
    pub fn on_detach(&self, host: &mut dyn ChatPaneHost, tool_call_id: &str) {
        host.detach_task(tool_call_id);
    }

    // 21. refreshSelectionBubble
    pub fn refresh_selection_bubble(&mut self, host: &dyn ChatPaneHost, pointer: Option<ChatPanePointerPos>) {
        if !self.props.selection_quote_enabled {
            return;
        }
        let mut next = if self.selection_dismissed {
            None
        } else {
            host.current_selection_anchor()
        };
        if let Some(ref mut anchor) = next {
            let carry = self.selection_bubble.as_ref().filter(|prev| {
                prev.quote == anchor.quote
                    && prev.x == anchor.x
                    && prev.y == anchor.y
                    && prev.bottom == anchor.bottom
            });
            let px = pointer.as_ref().map(|p| p.x).or_else(|| carry.and_then(|c| c.px));
            let py = pointer.as_ref().map(|p| p.y).or_else(|| carry.and_then(|c| c.py));
            if let (Some(x), Some(y)) = (px, py) {
                anchor.px = Some(x);
                anchor.py = Some(y);
            }
        }
        self.selection_bubble = next;
    }

    // 22. onChatMouseup
    pub fn on_chat_mouseup(&mut self, host: &dyn ChatPaneHost, x: f64, y: f64, is_context_click: bool) {
        if is_context_click {
            return;
        }
        self.selection_keyboard = false;
        let ptr = if x != 0.0 || y != 0.0 {
            Some(ChatPanePointerPos { x, y })
        } else {
            None
        };
        self.refresh_selection_bubble(host, ptr);
    }

    // 23. onChatPointerdown
    pub fn on_chat_pointerdown(&mut self) {
        self.selection_pointer_down = true;
        self.selection_keyboard = false;
    }

    // 24. onChatContextMenu
    pub fn on_chat_context_menu(
        &mut self,
        host: &mut dyn ChatPaneHost,
        x: f64,
        y: f64,
        target_is_editable: bool,
        target_is_table: bool,
    ) -> bool {
        if host.open_file_context_menu(&self.props.cwd, x, y) {
            if self.selection_bubble.is_some() {
                self.on_selection_bubble_close();
            }
            return true;
        }
        if target_is_editable {
            return false;
        }
        if host.table_selection_at(target_is_table).is_some() {
            self.selection_pointer_down = false;
            if self.selection_bubble.is_some() {
                self.on_selection_bubble_close();
            }
            host.show_table_selection_menu(x, y);
            return true;
        }
        if !host.selection_owned_by_root() || !host.selection_hit_by_pointer(x, y) {
            return false;
        }
        self.selection_pointer_down = false;
        let ptr = if self.selection_bubble.is_none() {
            Some(ChatPanePointerPos { x, y })
        } else {
            None
        };
        self.refresh_selection_bubble(host, ptr);
        if let Some(text) = host.current_selection_text() {
            host.trigger_selection_context_menu(&text);
            return true;
        }
        false
    }

    // 25. onDocPointerUp
    pub fn on_doc_pointer_up(&mut self, host: &dyn ChatPaneHost, button: u8) {
        if !self.selection_pointer_down {
            return;
        }
        self.selection_pointer_down = false;
        if button != 0 {
            return;
        }
        self.refresh_selection_bubble(host, None);
    }

    // 26. onChatKeyup
    pub fn on_chat_keyup(&mut self, host: &dyn ChatPaneHost, key: &str) {
        if key == "Escape" {
            return;
        }
        self.selection_keyboard = true;
        self.refresh_selection_bubble(host, None);
    }

    // 27. onDocSelectionChange
    pub fn on_doc_selection_change(&mut self, host: &dyn ChatPaneHost, focus_in_bubble: bool, has_non_collapsed_selection: bool) {
        self.selection_dismissed = false;
        self.selection_change_timer_active = true;
        if focus_in_bubble {
            return;
        }
        if has_non_collapsed_selection && !host.selection_owned_by_root() {
            self.selection_bubble = None;
            self.selection_change_timer_active = false;
            return;
        }
        if self.selection_pointer_down {
            return;
        }
        self.selection_change_timer_active = false;
        self.refresh_selection_bubble(host, None);
    }

    // 28. onSelectionBubbleClose
    pub fn on_selection_bubble_close(&mut self) {
        self.selection_bubble = None;
        self.selection_dismissed = true;
        self.selection_change_timer_active = false;
    }

    // 29. onSelectionAction
    pub fn on_selection_action(&mut self, host: &mut dyn ChatPaneHost, payload: ChatPaneSelectionAction) {
        self.selection_bubble = None;
        host.clear_window_selection();
        host.emit_quote_action(payload);
    }

    // 30. onTableSelectionQuote
    pub fn on_table_selection_quote(&mut self, host: &mut dyn ChatPaneHost, markdown: &str) {
        self.on_selection_action(
            host,
            ChatPaneSelectionAction {
                action: "quote".to_string(),
                quote: markdown.to_string(),
            },
        );
    }

    // 31. turnSnapshot
    pub fn turn_snapshot(&self, turn: &ChatPaneTurn) -> Option<ChatPaneComposerSnapshot> {
        turn.snapshot.clone()
    }

    // 32. queueSnapshot
    pub fn queue_snapshot(&mut self, item: &ChatPaneQueuedItem) -> Option<ChatPaneComposerSnapshot> {
        if let Some(cached) = self.queue_snapshot_cache.get(&item.id) {
            return cached.clone();
        }
        let parsed = item
            .snapshot_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .map(|val| ChatPaneComposerSnapshot {
                plain_text: val
                    .get("plainText")
                    .or_else(|| val.get("plain_text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                inline_att_ids: val
                    .get("inlineAttIds")
                    .or_else(|| val.get("inline_att_ids"))
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                ..Default::default()
            });
        self.queue_snapshot_cache.insert(item.id.clone(), parsed.clone());
        parsed
    }

    // 33. turnResolverId
    pub fn turn_resolver_id(turn: &ChatPaneTurn) -> String {
        format!("{}:{}", turn.session_id.as_deref().unwrap_or(""), turn.id)
    }

    // 34. finishedToolCount
    pub fn finished_tool_count(turn: &ChatPaneTurn) -> usize {
        let mut count = 0usize;
        for block in &turn.blocks {
            if block.kind == "tool" {
                if let Some(tool) = &block.tool {
                    if tool.status != "running" {
                        count += 1;
                    }
                }
            }
        }
        for tool in &turn.tools {
            if tool.status != "running" {
                count += 1;
            }
        }
        count
    }

    // 35. turnResolverSignature
    pub fn turn_resolver_signature(&mut self, turn: &ChatPaneTurn) -> String {
        let id = Self::turn_resolver_id(turn);
        if let Some(sig) = self.turn_resolver_signatures.get(&id) {
            return sig.clone();
        }
        let mut paths: Vec<String> = Vec::new();
        for tool in &turn.tools {
            paths.extend(tool.file_paths.iter().cloned());
        }
        for block in &turn.blocks {
            if let Some(tool) = &block.tool {
                paths.extend(tool.file_paths.iter().cloned());
            }
        }
        let sig = format!("{}\0{}", Self::finished_tool_count(turn), paths.join("\0"));
        self.turn_resolver_signatures.insert(id, sig.clone());
        sig
    }

    // 36. turnResolvers
    pub fn turn_resolvers(&mut self, turn: &ChatPaneTurn) -> ChatPaneTurnResolvers {
        let cwd = self.props.cwd.clone();
        let sig = self.turn_resolver_signature(turn);
        let key = format!("{cwd}\0{sig}");
        let id = Self::turn_resolver_id(turn);
        if let Some(hit) = self.turn_resolver_cache.get(&id) {
            if hit.key == key {
                return hit.clone();
            }
        }
        let mut file_paths = Vec::new();
        for tool in &turn.tools {
            file_paths.extend(tool.file_paths.iter().cloned());
        }
        for block in &turn.blocks {
            if let Some(tool) = &block.tool {
                file_paths.extend(tool.file_paths.iter().cloned());
            }
        }
        let entry = ChatPaneTurnResolvers { key, file_paths, cwd };
        self.turn_resolver_cache.insert(id, entry.clone());
        entry
    }

    // 37. turnFilePathResolver
    pub fn turn_file_path_resolver(&mut self, turn: &ChatPaneTurn, raw_path: &str) -> Option<String> {
        let resolver = self.turn_resolvers(turn);
        if raw_path.starts_with('/') || raw_path.contains(':') {
            return Some(raw_path.to_string());
        }
        if let Some(hit) = resolver.file_paths.iter().find(|p| p.ends_with(raw_path)) {
            return Some(hit.clone());
        }
        if resolver.cwd.is_empty() {
            None
        } else {
            Some(format!("{}/{}", resolver.cwd.trim_end_matches('/'), raw_path.trim_start_matches('/')))
        }
    }

    // 38. turnImageResolver
    pub fn turn_image_resolver(&mut self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn, src: &str) -> String {
        if let Some(resolved) = self.turn_file_path_resolver(turn, src) {
            host.resolve_image_url(&resolved)
        } else {
            host.resolve_image_url(src)
        }
    }

    // 39. ordinaryMedia
    pub fn ordinary_media(
        &self,
        attachments: &[ChatPaneAttachment],
        snapshot: Option<&ChatPaneComposerSnapshot>,
    ) -> Vec<ChatPaneAttachment> {
        let hidden: HashSet<String> = snapshot
            .map(|snap| {
                snap.attachments
                    .iter()
                    .filter(|e| e.purpose.as_deref() == Some("browser-screenshot"))
                    .map(|e| format!("{}:{}", e.session_id.as_deref().unwrap_or(""), e.file_id.as_deref().unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default();
        let filtered: Vec<ChatPaneAttachment> = attachments
            .iter()
            .filter(|a| Self::is_media_attachment(a))
            .filter(|e| !hidden.contains(&format!("{}:{}", e.session_id.as_deref().unwrap_or(""), e.file_id.as_deref().unwrap_or(""))))
            .cloned()
            .collect();
        if hidden.is_empty() {
            filtered
        } else {
            filtered
                .into_iter()
                .enumerate()
                .map(|(i, mut e)| {
                    e.media_ordinal = Some(i + 1);
                    e
                })
                .collect()
        }
    }

    // 40. openTurnBrowserReference
    pub fn open_turn_browser_reference(&self, host: &mut dyn ChatPaneHost, turn: &ChatPaneTurn, id: &str) -> bool {
        let Some(snapshot) = self.turn_snapshot(turn) else {
            host.notify_warning(&host.translate("browserReference.missing"));
            return false;
        };
        let Some(reference) = snapshot.browser_references.iter().find(|r| r.id == id) else {
            host.notify_warning(&host.translate("browserReference.missing"));
            return false;
        };
        let Some(capture) = snapshot.browser_captures.iter().find(|c| c.id == reference.capture_id) else {
            host.notify_warning(&host.translate("browserReference.missing"));
            return false;
        };
        let thumbnail = capture
            .screenshot_attachment_id
            .as_deref()
            .and_then(|att_id| snapshot.attachments.iter().find(|a| a.att_id.as_deref() == Some(att_id)))
            .and_then(|a| a.thumbnail_url.as_deref());
        if !self.props.browser_reference_host_available {
            host.open_browser_reference_details(reference, capture, thumbnail, true);
            return true;
        }
        let should_locate = host.edit_browser_reference(reference, capture, thumbnail, true);
        if should_locate && !host.locate_browser_capture(capture) {
            host.notify_warning(&host.translate("browserReference.stale"));
            return false;
        }
        true
    }

    // 41. queueMediaAttachments
    pub fn queue_media_attachments(&mut self, item: &ChatPaneQueuedItem) -> Vec<ChatPaneAttachment> {
        let snap = self.queue_snapshot(item);
        self.ordinary_media(&item.attachments, snap.as_ref())
    }

    // 42. queueFileAttachments
    pub fn queue_file_attachments(&self, item: &ChatPaneQueuedItem) -> Vec<ChatPaneAttachment> {
        self.queue_strip_attachments(item)
            .into_iter()
            .filter(|a| a.kind == "file")
            .collect()
    }

    // 43. stripInlineAttachments
    pub fn strip_inline_attachments(text: &str, atts: &[ChatPaneAttachment]) -> Vec<ChatPaneAttachment> {
        let links = crate::packages::app_composer::src::model::inlineLinks::parse_attachment_links(text);
        if links.is_empty() {
            return atts.to_vec();
        }
        let mut hidden_files: HashSet<usize> = HashSet::new();
        for link in links {
            if let Some(raw_id) = link.attrs.get("attId").and_then(Value::as_str) {
                if let Ok(num) = raw_id.parse::<usize>() {
                    if num > 0 && num <= atts.len() {
                        hidden_files.insert(num);
                    }
                }
            }
        }
        if hidden_files.is_empty() {
            return atts.to_vec();
        }
        let mut file_position = 0usize;
        atts.iter()
            .filter(|att| {
                if att.kind == "file" {
                    file_position += 1;
                    !hidden_files.contains(&file_position)
                } else {
                    true
                }
            })
            .cloned()
            .collect()
    }

    // 44. queueStripAttachments
    pub fn queue_strip_attachments(&self, item: &ChatPaneQueuedItem) -> Vec<ChatPaneAttachment> {
        Self::strip_inline_attachments(&item.text, &item.attachments)
    }

    // 45. stripSnapshotAttachments
    pub fn strip_snapshot_attachments(snapshot: &ChatPaneComposerSnapshot, atts: &[ChatPaneAttachment]) -> Vec<ChatPaneAttachment> {
        let hidden: HashSet<&str> = snapshot.inline_att_ids.iter().map(String::as_str).collect();
        if hidden.is_empty() {
            return atts.to_vec();
        }
        atts.iter()
            .filter(|att| {
                let id_match = att.att_id.as_deref().map(|id| hidden.contains(id)).unwrap_or(false)
                    || att.file_id.as_deref().map(|id| hidden.contains(id)).unwrap_or(false);
                !id_match
            })
            .cloned()
            .collect()
    }

    // 46. queueDisabled
    pub fn queue_disabled(&self, item: &ChatPaneQueuedItem) -> bool {
        self.props.queue_busy || item.source == "sending"
    }

    // 47. onQueueBodyTap
    pub fn on_queue_body_tap(&self, host: &mut dyn ChatPaneHost, item: &ChatPaneQueuedItem) {
        if !self.props.hover_none_media {
            host.emit_queue_action(&item.id, "edit");
        }
    }

    // 48. onQueueDragStart
    pub fn on_queue_drag_start(&mut self, item: &ChatPaneQueuedItem) -> bool {
        if self.queue_disabled(item) {
            return false;
        }
        self.drag_from = Some(item.clone());
        true
    }

    // 49. onQueueDragOver
    pub fn on_queue_drag_over(&mut self, item: &ChatPaneQueuedItem, pointer_y: f64, rect_top: f64, rect_height: f64) {
        let compatible = self
            .drag_from
            .as_ref()
            .map(|from| !self.queue_disabled(item) && from.source == item.source)
            .unwrap_or(false);
        if !compatible {
            self.drag_over = None;
            return;
        }
        let after = pointer_y >= rect_top + rect_height / 2.0;
        self.drag_over = Some(ChatPaneDragOver {
            id: item.id.clone(),
            after,
        });
    }

    // 50. moveQueueItem
    pub fn move_queue_item(&self, host: &mut dyn ChatPaneHost, from: &ChatPaneQueuedItem, target: &ChatPaneQueuedItem, after: bool) -> bool {
        if self.queue_disabled(from) || target.source != from.source || target.id == from.id {
            return false;
        }
        if self.props.active_session_id != self.props.session_id {
            return false;
        }
        let group: Vec<&ChatPaneQueuedItem> = self
            .props
            .queued
            .iter()
            .filter(|e| e.source == from.source)
            .collect();
        let Some(start) = group.iter().position(|e| e.id == from.id) else {
            return false;
        };
        let Some(end) = group.iter().position(|e| e.id == target.id) else {
            return false;
        };
        let before_idx = if after { end + 1 } else { end };
        let before = group.get(before_idx).copied();
        if before.map(|b| b.id.as_str()) == Some(group[start].id.as_str()) {
            return false;
        }
        if let Some(next_after_start) = group.get(start + 1) {
            if before.map(|b| b.id.as_str()) == Some(next_after_start.id.as_str()) {
                return false;
            }
        }
        host.reorder_queue(&from.id, before.map(|b| b.id.as_str()));
        true
    }

    // 51. moveByKey
    pub fn move_by_key(&self, host: &mut dyn ChatPaneHost, item: &ChatPaneQueuedItem, offset: isize) -> bool {
        let Some(idx) = self.props.queued.iter().position(|q| q.id == item.id) else {
            return false;
        };
        let target_idx = idx as isize + offset;
        if target_idx < 0 || (target_idx as usize) >= self.props.queued.len() {
            return false;
        }
        let target = &self.props.queued[target_idx as usize];
        self.move_queue_item(host, item, target, offset > 0)
    }

    // 52. onQueueDrop
    pub fn on_queue_drop(&mut self, host: &mut dyn ChatPaneHost, item: &ChatPaneQueuedItem, pointer_y: f64, rect_top: f64, rect_height: f64) {
        let Some(from) = self.drag_from.clone() else {
            return;
        };
        self.on_queue_drag_over(item, pointer_y, rect_top, rect_height);
        if let Some(over) = self.drag_over.clone() {
            self.move_queue_item(host, &from, item, over.after);
        }
        self.on_queue_drag_end();
    }

    // 53. onQueueDragEnd
    pub fn on_queue_drag_end(&mut self) {
        self.drag_from = None;
        self.drag_over = None;
    }

    // 54. defaultSkillPath
    pub fn default_skill_path(&self, name: &str) -> Option<String> {
        let lower = name.to_lowercase();
        self.props
            .skills
            .iter()
            .find(|(skill_name, _)| skill_name.to_lowercase() == lower)
            .map(|(_, path)| path.clone())
    }

    // 55. canEditTurn
    pub fn can_edit_turn(&self, turn: &ChatPaneTurn) -> bool {
        if self.props.read_only || !self.props.undoable || self.props.working {
            return false;
        }
        let last_compaction_idx = self
            .props
            .turns
            .iter()
            .rposition(|t| t.role == "compaction" && t.compaction.as_ref().and_then(|c| c.error.as_ref()).is_none());
        let start = last_compaction_idx.map(|i| i + 1).unwrap_or(0);
        self.props.turns[start..]
            .iter()
            .any(|t| t.id == turn.id && t.undo_turn_id.is_some())
    }

    // 56. canOpenCompactionSummary
    pub fn can_open_compaction_summary(&self, turn: &ChatPaneTurn) -> bool {
        !turn.text.is_empty() && self.props.panel_has_open_compaction
    }

    // 57. isCompactionSummaryOpen
    pub fn is_compaction_summary_open(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> bool {
        self.can_open_compaction_summary(turn) && host.is_compaction_open(&turn.id)
    }

    // 58. compactionBaseLabel
    pub fn compaction_base_label(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        if turn.compaction.as_ref().and_then(|c| c.trigger.as_deref()) == Some("auto") {
            host.translate("conversation.compactedAuto")
        } else {
            host.translate("conversation.compactedPlain")
        }
    }

    // 59. compactionFailedTitle
    pub fn compaction_failed_title(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        if turn.compaction.as_ref().and_then(|c| c.trigger.as_deref()) == Some("auto") {
            host.translate("conversation.compactionFailedAuto")
        } else {
            host.translate("conversation.compactionFailed")
        }
    }

    // 60. compactionFailureDetail
    pub fn compaction_failure_detail(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        let Some(error) = turn.compaction.as_ref().and_then(|c| c.error.as_ref()) else {
            return String::new();
        };
        let mut meta = vec![error.code.clone()];
        if let Some(status) = error.status_code {
            meta.push(format!("HTTP {status}"));
        }
        if let Some(req_id) = error.request_id.as_deref().filter(|s| !s.is_empty()) {
            meta.push(req_id.to_string());
        }
        format!("{}\n{}", host.format_provider_error(&error.message), meta.join(" · "))
    }

    // 61. compactionTokenDelta
    pub fn compaction_token_delta(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        let Some(c) = &turn.compaction else {
            return String::new();
        };
        let (Some(before), Some(after)) = (c.tokens_before, c.tokens_after) else {
            return String::new();
        };
        format!(
            "{} -> {}",
            host.format_tokens_label(before),
            host.format_tokens_label(after)
        )
    }

    // 62. compactionSavedLabel
    pub fn compaction_saved_label(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        let Some(c) = &turn.compaction else {
            return String::new();
        };
        let (Some(before), Some(after)) = (c.tokens_before, c.tokens_after) else {
            return String::new();
        };
        let saved = before - after;
        if saved <= 0 {
            return String::new();
        }
        format!("-{}", host.format_tokens_label(saved))
    }

    // 63. turnTimeLabel
    pub fn turn_time_label(&self, host: &dyn ChatPaneHost, turn: &ChatPaneTurn) -> String {
        let stamp = turn.ended_at.as_deref().or(turn.created_at.as_deref());
        match stamp {
            Some(s) if !s.is_empty() => host.format_message_time(s, &host.translate("conversation.yesterday")),
            _ => String::new(),
        }
    }

    // 64. onUndo
    pub fn on_undo(&mut self, host: &mut dyn ChatPaneHost, turn: &ChatPaneTurn) -> bool {
        let title = host.translate("conversation.undo");
        let message = host.translate("conversation.undoConfirm");
        if host.confirm_undo(&title, &message) {
            return self.confirm_edit_message(host, turn);
        }
        false
    }

    // 65. confirmEditMessage
    pub fn confirm_edit_message(&mut self, host: &mut dyn ChatPaneHost, turn: &ChatPaneTurn) -> bool {
        if self.undoing_turn_id.is_some() {
            return false;
        }
        let Some(undo_turn_id) = turn.undo_turn_id.clone() else {
            return false;
        };
        self.undoing_turn_id = Some(turn.id.clone());
        self.undo_fallback_active = true;
        host.emit_edit_message(undo_turn_id, turn.text.clone(), turn.attachments.clone());
        true
    }

    // 66. copyConversation
    pub fn copy_conversation(&mut self, host: &mut dyn ChatPaneHost) -> bool {
        if self.props.turns.is_empty() {
            return false;
        }
        let mut lines = Vec::new();
        for turn in &self.props.turns {
            if matches!(turn.role.as_str(), "compaction" | "cron" | "goal") {
                continue;
            }
            let role_label = if turn.role == "user" { "User" } else { "Assistant" };
            let content = turn.text.trim();
            if !content.is_empty() {
                lines.push(format!("**{role_label}**\n\n{content}"));
            }
        }
        let markdown = lines.join("\n\n---\n\n");
        let ok = host.copy_text(&markdown, None);
        if ok {
            self.copied_conversation = true;
            host.emit_copy_conversation_copied();
        }
        ok
    }

    // 67. assistantRunEndingAt
    pub fn assistant_run_ending_at(&self, index: usize) -> Vec<ChatPaneTurn> {
        let mut run = Vec::new();
        let mut i = index as isize;
        while i >= 0 {
            let turn = &self.props.turns[i as usize];
            if turn.role != "assistant" {
                break;
            }
            run.push(turn.clone());
            i -= 1;
        }
        run.reverse();
        run
    }

    // 68. stableAssistantRun
    pub fn stable_assistant_run(&mut self, index: usize) -> Vec<ChatPaneTurn> {
        let run = self.assistant_run_ending_at(index);
        let Some(last) = run.last() else {
            return run;
        };
        if let Some(known) = self.assistant_run_cache.get(&last.id) {
            if known.len() == run.len() && known.iter().zip(run.iter()).all(|(a, b)| a == b) {
                return known.clone();
            }
        }
        self.assistant_run_cache.insert(last.id.clone(), run.clone());
        run
    }

    // 69. assistantRunFinalText
    pub fn assistant_run_final_text(&self, index: usize) -> String {
        let run = self.assistant_run_ending_at(index);
        for turn in run.iter().rev() {
            let text = Self::turn_visible_final_text_inner(turn);
            if !text.is_empty() {
                return text;
            }
        }
        String::new()
    }

    // 70. assistantRunHasOutput
    pub fn assistant_run_has_output(&self, index: usize) -> bool {
        self.assistant_run_ending_at(index)
            .iter()
            .any(Self::turn_has_output_inner)
    }

    // 71. assistantRunFinalTurn
    pub fn assistant_run_final_turn(&self, index: usize) -> Option<ChatPaneTurn> {
        self.assistant_run_ending_at(index).pop()
    }

    // 72. finalSummaryText
    pub fn final_summary_text(&self) -> String {
        for i in (0..self.props.turns.len()).rev() {
            if self.props.turns[i].role == "assistant" {
                return self.assistant_run_final_text(i);
            }
        }
        String::new()
    }

    // 73. copyFinalSummary
    pub fn copy_final_summary(&mut self, host: &mut dyn ChatPaneHost) -> bool {
        let text = self.final_summary_text();
        if text.trim().is_empty() {
            return false;
        }
        let ok = host.copy_text(&text, None);
        if ok {
            self.copied_conversation = true;
            host.emit_copy_conversation_copied();
        }
        ok
    }

    // 74. transcriptAux
    pub fn transcript_aux(&mut self, host: &mut dyn ChatPaneHost, id: &str, present: bool) {
        self.transcript_aux_bindings.insert(id.to_string(), present);
        host.observe_transcript_aux(id, present);
    }

    // 75. historyTurnKey
    pub fn history_turn_key(turn: &ChatPaneTurn) -> String {
        turn.id.clone()
    }

    // 76. historyTurnKind
    pub fn history_turn_kind(turn: &ChatPaneTurn) -> String {
        turn.role.clone()
    }

    // 77. historyTurnEstimate
    pub fn history_turn_estimate(&self, turn: &ChatPaneTurn) -> f64 {
        self.estimate_turn_height(turn) + if turn.role == "assistant" { 10.0 } else { 16.0 }
    }

    // 78. revealTurn
    pub fn reveal_turn(&self, host: &mut dyn ChatPaneHost, id: &str) -> Option<String> {
        host.reveal_history_turn(id)
    }

    // 79. isAssistantRunEnd
    pub fn is_assistant_run_end(&self, index: usize) -> bool {
        let Some(turn) = self.props.turns.get(index) else {
            return false;
        };
        if turn.role != "assistant" {
            return false;
        }
        match self.props.turns.get(index + 1) {
            Some(next) => next.role != "assistant",
            None => true,
        }
    }

    // 80. copyAssistantRun
    pub fn copy_assistant_run(&mut self, host: &mut dyn ChatPaneHost, index: usize) -> bool {
        let Some(turn_id) = self.props.turns.get(index).map(|t| t.id.clone()) else {
            return false;
        };
        let text = self.assistant_run_final_text(index);
        if text.trim().is_empty() {
            return false;
        }
        let ok = host.copy_text(&text, None);
        if ok {
            self.copied_turn = Some(turn_id);
        }
        ok
    }

    // 81. copyUserMessage
    pub fn copy_user_message(&mut self, host: &mut dyn ChatPaneHost, turn: &ChatPaneTurn) -> bool {
        let snap = self.turn_snapshot(turn);
        let text = snap
            .as_ref()
            .map(|s| s.plain_text.clone())
            .unwrap_or_else(|| turn.text.clone());
        if text.trim().is_empty() {
            return false;
        }
        let ok = host.copy_text(&text, None);
        if ok {
            self.copied_turn = Some(turn.id.clone());
        }
        ok
    }

    // 82. measureUserText
    pub fn measure_user_text(&mut self, turn_id: &str, text: &str, scroll_height: f64, line_height: f64) {
        if !line_height.is_finite() || line_height <= 0.0 {
            return;
        }
        let trailing_blanks = text.bytes().rev().take_while(|b| *b == b'\n').count();
        let adj = trailing_blanks.saturating_sub(1) as f64 * line_height;
        let content_height = scroll_height - adj;
        if content_height > line_height * (CHAT_PANE_USER_TEXT_CLAMP_LINES as f64) + 1.0 {
            self.clampable_user_turns.insert(turn_id.to_string());
        } else {
            self.clampable_user_turns.remove(turn_id);
        }
    }

    // 83. registerUserTextEl
    pub fn register_user_text_el(&mut self, turn_id: &str, el_id: Option<&str>) {
        match el_id {
            Some(id) => {
                self.user_text_els.insert(turn_id.to_string(), id.to_string());
            }
            None => {
                self.user_text_els.remove(turn_id);
            }
        }
    }

    // 84. queueClampId
    pub fn queue_clamp_id(item: &ChatPaneQueuedItem) -> String {
        format!("queue:{}", item.id)
    }

    // 85. userTextContent
    pub fn user_text_content(&self, turn: &ChatPaneTurn) -> Option<String> {
        if let Some(snap) = self.turn_snapshot(turn) {
            return if snap.plain_text.is_empty() {
                None
            } else {
                Some(snap.plain_text)
            };
        }
        if let Some(act) = &turn.skill_activation {
            if act.has_pill {
                return act.args.clone().filter(|s| !s.is_empty());
            }
            let path = act.path.as_deref().unwrap_or("");
            let pill = format!("@{}:{}", act.name, path);
            return Some(match act.args.as_deref() {
                Some(args) if !args.is_empty() => format!("{pill} {args}"),
                _ => pill,
            });
        }
        if !turn.skill_activations.is_empty() {
            return if turn.text.is_empty() {
                None
            } else {
                Some(turn.text.clone())
            };
        }
        if let Some(cmd) = &turn.plugin_command {
            return if cmd.args.is_empty() {
                None
            } else {
                Some(cmd.args.clone())
            };
        }
        if turn.text.is_empty() {
            None
        } else {
            Some(turn.text.clone())
        }
    }

    // 86. isCommandArgs
    pub fn is_command_args(turn: &ChatPaneTurn) -> bool {
        turn.plugin_command.is_some()
    }

    // 87. isUserTextClamped
    pub fn is_user_text_clamped(&self, turn_id: &str) -> bool {
        self.clampable_user_turns.contains(turn_id) && !self.expanded_user_turns.contains(turn_id)
    }

    // 88. toggleUserText
    pub fn toggle_user_text(&mut self, host: &mut dyn ChatPaneHost, turn_id: &str) {
        let collapsing = self.expanded_user_turns.contains(turn_id);
        if collapsing {
            host.pin_scroll(turn_id);
            self.expanded_user_turns.remove(turn_id);
        } else {
            self.expanded_user_turns.insert(turn_id.to_string());
        }
    }

    // 89. isMediaAttachment
    pub fn is_media_attachment(att: &ChatPaneAttachment) -> bool {
        att.kind == "image" || att.kind == "video"
    }

    // 90. mediaAttachments
    pub fn media_attachments(&self, turn: &ChatPaneTurn) -> Vec<ChatPaneAttachment> {
        let snap = self.turn_snapshot(turn);
        self.ordinary_media(&turn.attachments, snap.as_ref())
    }

    // 91. fileAttachments
    pub fn file_attachments(&self, turn: &ChatPaneTurn) -> Vec<ChatPaneAttachment> {
        let base = match self.turn_snapshot(turn) {
            Some(snap) => Self::strip_snapshot_attachments(&snap, &turn.attachments),
            None => Self::strip_inline_attachments(&turn.text, &turn.attachments),
        };
        base.into_iter().filter(|a| !Self::is_media_attachment(a)).collect()
    }

    // 92. railImageIndex
    pub fn rail_image_index(&mut self, attachment: &ChatPaneAttachment, source_id: &str) -> Option<usize> {
        let mut list: Vec<(String, ChatPaneAttachment)> = Vec::new();
        for turn in &self.props.turns {
            for att in self.media_attachments(turn) {
                if att.kind == "image" {
                    list.push((turn.id.clone(), att));
                }
            }
        }
        let queued = self.props.queued.clone();
        for item in &queued {
            let sid = Self::queue_clamp_id(item);
            for att in self.queue_media_attachments(item) {
                if att.kind == "image" {
                    list.push((sid.clone(), att));
                }
            }
        }
        let matches: Vec<(usize, &(String, ChatPaneAttachment))> = list
            .iter()
            .enumerate()
            .filter(|(_, (sid, entry))| {
                sid == source_id
                    && entry.file_id == attachment.file_id
                    && entry.url == attachment.url
                    && entry.name == attachment.name
                    && entry.size == attachment.size
            })
            .collect();
        if matches.is_empty() {
            return None;
        }
        if let Some((idx, _)) = matches.iter().find(|(_, (_, entry))| {
            attachment.media_ordinal.is_some() && entry.media_ordinal == attachment.media_ordinal
        }) {
            return Some(*idx);
        }
        Some(matches[0].0)
    }

    // 93. railMedia
    pub fn rail_media(&self, attachment: &ChatPaneAttachment) -> ChatPaneToolMedia {
        ChatPaneToolMedia {
            kind: attachment.kind.clone(),
            url: attachment.url.clone(),
            name: attachment.name.clone(),
            media_type: attachment.media_type.clone(),
            size: attachment.size,
            file_id: attachment.file_id.clone(),
        }
    }

    // 94. openRailMedia
    pub fn open_rail_media(&mut self, attachment: &ChatPaneAttachment, source_id: &str) {
        if !Self::is_media_attachment(attachment) {
            return;
        }
        self.media_lightbox_index = self.rail_image_index(attachment, source_id);
        self.media_lightbox = Some(self.rail_media(attachment));
    }

    // 95. isStreamingRenderBlock
    pub fn is_streaming_render_block(&self, turn: &ChatPaneTurn, block: &ChatPaneBlock) -> bool {
        self.streaming_tail_index(turn) == Some(block.source_index)
    }

    // 96. isStreamingActivityRun
    pub fn is_streaming_activity_run(&self, turn: &ChatPaneTurn, block: &ChatPaneBlock) -> bool {
        let Some(last) = block.items.last() else {
            return false;
        };
        self.streaming_tail_index(turn) == Some(last.source_index)
    }

    // 97. isLiveActivityRun
    pub fn is_live_activity_run(&self, turn: &ChatPaneTurn, block: &ChatPaneBlock) -> bool {
        let Some(last) = block.items.last() else {
            return false;
        };
        self.activity_run_tail_index(turn) == Some(last.source_index)
    }

    // 98. activityRunTailIndex
    pub fn activity_run_tail_index(&self, turn: &ChatPaneTurn) -> Option<usize> {
        if self.streaming_turn_id() != Some(turn.id.as_str()) {
            return None;
        }
        if self.turn_parked(turn) {
            return None;
        }
        turn.blocks.last().map(|b| b.source_index)
    }

    // 99. turnParked
    pub fn turn_parked(&self, turn: &ChatPaneTurn) -> bool {
        if self.streaming_turn_id() != Some(turn.id.as_str()) {
            return false;
        }
        if turn.has_parked_interaction {
            return true;
        }
        turn.tools.iter().any(|t| {
            self.props.pending_approval_tool_ids.contains(&t.id)
                || self.props.pending_question_tool_ids.contains(&t.id)
        })
    }

    // 100. assistantFold
    pub fn assistant_fold(&self, turn: &ChatPaneTurn) -> ChatPaneFold {
        if turn.role != "assistant" {
            return ChatPaneFold::default();
        }
        let last_text_idx = turn.blocks.iter().rposition(|b| b.kind == "text" && !b.text.is_empty());
        match last_text_idx {
            Some(idx) if idx > 0 => ChatPaneFold {
                folded: turn.blocks[..idx].to_vec(),
                visible: turn.blocks[idx..].to_vec(),
            },
            _ => ChatPaneFold {
                folded: Vec::new(),
                visible: turn.blocks.clone(),
            },
        }
    }

    // 101. assistantVisibleBlocks
    pub fn assistant_visible_blocks(&self, turn: &ChatPaneTurn) -> Vec<ChatPaneBlock> {
        let fold = self.assistant_fold(turn);
        let blocks = if self.props.inspector || !self.props.turn_folding {
            let mut all = fold.folded;
            all.extend(fold.visible);
            all
        } else {
            fold.visible
        };
        blocks
            .into_iter()
            .filter(|b| b.kind != "text" || !b.text.is_empty())
            .collect()
    }

    // 102. estimateTurnHeight
    pub fn estimate_turn_height(&self, turn: &ChatPaneTurn) -> f64 {
        if turn.role == "user" {
            let text_len = self.user_text_content(turn).map(|s| s.len()).unwrap_or(0);
            let lines = ((text_len / 60).max(1)).min(if self.expanded_user_turns.contains(&turn.id) {
                usize::MAX
            } else {
                CHAT_PANE_USER_TEXT_CLAMP_LINES
            });
            let attachments = turn.attachments.len() + turn.inline_attachments.len();
            return 24.0 + (lines as f64) * 20.0 + (attachments as f64) * 32.0;
        }
        if turn.role != "assistant" {
            return 60.0;
        }
        let fold = self.assistant_fold(turn);
        let folded = !self.props.inspector
            && self.props.turn_folding
            && !fold.folded.is_empty()
            && self.streaming_turn_id() != Some(turn.id.as_str());
        let visible = if folded {
            fold.visible
        } else {
            let mut all = fold.folded;
            all.extend(fold.visible);
            all
        };
        let mut height = 30.0 + if folded { 28.0 } else { 0.0 };
        for block in visible {
            if block.kind == "text" && !block.text.is_empty() {
                height += ((block.text.len() as f64 / 50.0).ceil() * 24.0).max(24.0);
            } else if block.kind == "activity-run" {
                let count = if self.props.inspector || !self.props.activity_run_folding {
                    block.items.len()
                } else {
                    1
                };
                height += (count as f64) * 28.0;
            } else if matches!(
                block.kind.as_str(),
                "thinking" | "tool" | "notification" | "context"
            ) {
                height += 28.0;
            }
        }
        height
    }

    // 103. streamingTailIndex
    pub fn streaming_tail_index(&self, turn: &ChatPaneTurn) -> Option<usize> {
        if self.streaming_turn_id() != Some(turn.id.as_str()) || self.turn_parked(turn) {
            return None;
        }
        turn.blocks.last().map(|b| b.source_index)
    }
}
