//! Desktop methods ported from chat/ChatPane.rs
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
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(10.))
                                .text_color(th.text)
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(16.))
                                        .text_color(th.muted)
                                        .child("🗀"),
                                )
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(th.text)
                                        .child(ws_label.clone()),
                                ),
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
                            if dix == 0 && dirs.len() > 1 {
                                drow = drow.child(
                                    div()
                                        .h(px(18.))
                                        .px(px(6.))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(th.subtle)
                                        .border(px(0.5))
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
                    if !self.open_apps.is_empty() && !ws_root.is_empty() {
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
                            .border(px(0.5))
                            .border_color(th.line)
                            .bg(th.raised)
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
                            .child(div().w(px(0.5)).h(px(16.)).bg(th.line))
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
                                .bg(th.raised)
                                .border(px(0.5))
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
                            menu = menu.child(div().h(px(0.5)).mx(px(8.)).my(px(4.)).bg(th.line));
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
                            .border(px(0.5))
                            .border_color(th.line)
                            .bg(th.raised)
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
                    home.into_any_element()
                } else {
                    div()
                        .w(px(wordmark_w))
                        .flex()
                        .justify_center()
                        .pb(px(16.))
                        .child(
                            div()
                                .w(px(64.))
                                .h(px(64.))
                                .rounded(px(14.))
                                .bg(th.accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .child(
                                    div()
                                        .text_size(px(28.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                                        .child("K"),
                                ),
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
                                            .border(px(0.5))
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
                                            .border(px(0.5))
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
                            .border(px(0.5))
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
                                .border(px(0.5))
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
                                .border(px(0.5))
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
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    div()
                        .text_size(px(16.))
                        .text_color(th.muted)
                        .child("◌"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(self.locale(), "hdr.loading")),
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
                        .h_full()
                        .overflow_y_scroll()
                        .scrollbar_width(px(SCROLLBAR_W))
                        .track_scroll(&self.scroll)
                        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                            let dy = match ev.delta {
                                ScrollDelta::Lines(p) => p.y,
                                ScrollDelta::Pixels(p) => f32::from(p.y),
                            };
                            if dy < 0.0 {
                                this.try_load_older();
                                if this.at_bottom {
                                    this.at_bottom = false;
                                    cx.notify();
                                }
                            } else if dy > 0.0 {
                                let was = this.at_bottom;
                                this.at_bottom = true;
                                if this.pill_new {
                                    this.pill_new = false;
                                }
                                if !was {
                                    cx.notify();
                                }
                            }
                        }))
                        .flex()
                        .flex_col()
                        .items_center()
                        .px(px(CHAT_PAD_X))
                        .pt(px(22.))
                        .pb(px(26.))
                        .children(turn_rows),
                )
                .child(agent_tabs_el.unwrap_or_else(|| div().into_any_element()))
                .child(toc_el)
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
                                div()
                                    .id("jump-pill")
                                    .px(px(12.))
                                    .py(px(6.))
                                    .rounded_full()
                                    .bg(th.surface)
                                    .border(px(0.5))
                                    .border_color(th.line)
                                    .shadow_sm()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .cursor_pointer()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(th.text)
                                            .child("↓"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(th.text)
                                            .child(self.tr_text("回到底部")),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.scroll.scroll_to_bottom();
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
                                                cell.set(f32::from(bounds.size.height));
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
                                            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 0.),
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
                                        let shell_tasks: Vec<TaskRow> = session_tasks
                                            .iter()
                                            .filter(|task| {
                                                task.kind == "shell" || task.kind == "other"
                                            })
                                            .cloned()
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
                                                .border(px(0.5))
                                                .border_color(th.line)
                                                .bg(th.raised)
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
                                                            "待办进度".to_string(),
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
                                                        ("目标".to_string(), wall)
                                                    }
                                                    _ => ("计划".to_string(), String::new()),
                                                };
                                            let mut head = div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(12.))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(th.text)
                                                        .child(ptitle),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .text_color(th.muted)
                                                        .child(pmeta),
                                                )
                                                .child(div().flex_1());
                                            if panel_kind == "goal" {
                                                let gstatus =
                                                    self.goal_status.clone().unwrap_or_default();
                                                if gstatus != "complete" && !self.goal_editing {
                                                    let btn_edit = self.settings_btn(
                                                        "dock-goal-edit",
                                                        "编辑",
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
                                                }
                                                if gstatus == "active" {
                                                    let btn_pause = self.settings_btn(
                                                        "dock-goal-pause",
                                                        "暂停",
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
                                                        "恢复",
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
                                                        if confirming { "确认取消?" } else { "取消目标" },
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
                                                    "关闭计划模式",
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
                                                "关闭",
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
                                                    if self.todo_items.is_empty() {
                                                        body = body.child(
                                                            div().text_size(px(12.)).text_color(th.muted).child("暂无待办"),
                                                        );
                                                    }
                                                    for (title, status) in &self.todo_items {
                                                        let mark = match status.as_str() {
                                                            "completed" | "done" => "☑",
                                                            "in_progress" => "◐",
                                                            _ => "○",
                                                        };
                                                        body = body.child(
                                                            div()
                                                                .text_size(px(12.))
                                                                .text_color(th.text)
                                                                .child(format!("{mark} {title}")),
                                                        );
                                                    }
                                                }
                                                "goal" => {
                                                    if self.goal_editing {
                                                        body = body.child(
                                                            self.settings_input_el(&self.goal_edit_in, th),
                                                        );
                                                        let btn_save = self.settings_btn(
                                                            "dock-goal-save",
                                                            "保存",
                                                            th,
                                                            cx,
                                                            |this, cx| {
                                                                let v = this.goal_edit_in.read(cx).value().trim().to_string();
                                                                if v.is_empty() || v.chars().count() > 4000 {
                                                                    this.settings_error = Some("目标不能为空且不超过 4000 字".into());
                                                                    cx.notify();
                                                                    return;
                                                                }
                                                                this.goal_editing = false;
                                                                if let Some(id) = this.selected.clone() {
                                                                    let _ = this.cmd_tx.send(UiCmd::GoalControl(id, "edit".into(), Some(v)));
                                                                }
                                                                cx.notify();
                                                            },
                                                        );
                                                        let btn_cancel_edit = self.settings_btn(
                                                            "dock-goal-edit-cancel",
                                                            "取消",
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
                                                        if let Some(g) = &self.goal_text {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.text).child(g.clone()),
                                                            );
                                                        }
                                                        if let Some((judge_text, rejected)) = self.goal_judge_line() {
                                                            body = body.child(
                                                                div()
                                                                    .text_size(px(11.))
                                                                    .text_color(if rejected { th.danger } else { th.muted })
                                                                    .child(format!("{} {judge_text}", if rejected { "⚠" } else { "◌" })),
                                                            );
                                                        }
                                                    }
                                                }
                                                "plan" => {
                                                    match &plan_latest {
                                                        Some(text) => {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.text).child(text.clone()),
                                                            );
                                                        }
                                                        None => {
                                                            body = body.child(
                                                                div().text_size(px(12.)).text_color(th.muted).child("暂无计划内容"),
                                                            );
                                                        }
                                                    }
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
                                                            let mut row = div()
                                                                .flex()
                                                                .gap_2()
                                                                .text_size(px(12.))
                                                                .items_center()
                                                                .child(
                                                                    div()
                                                                        .flex_none()
                                                                        .text_color(if task.state == "failed" || task.state == "timed_out" || task.state == "lost" {
                                                                            th.danger
                                                                        } else {
                                                                            th.muted
                                                                        })
                                                                        .child(state_label.clone()),
                                                                )
                                                                .child(
                                                                    div()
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
                                                                        ),
                                                                );
                                                            if !meta.is_empty() {
                                                                row = row.child(
                                                                    div().flex_none().text_color(th.muted).child(meta.clone()),
                                                                );
                                                            }
                                                            if !duration.is_empty() {
                                                                row = row.child(
                                                                    div().flex_none().text_color(th.muted).child(duration.clone()),
                                                                );
                                                            }
                                                            if running && !task.detached && !detach_tool.is_empty() {
                                                                row = row.child(
                                                                    div()
                                                                        .id(("dock-task-detach", ix))
                                                                        .flex_none()
                                                                        .cursor_pointer()
                                                                        .px(px(6.))
                                                                        .py(px(2.))
                                                                        .rounded(px(6.))
                                                                        .border(px(0.5))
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
                                                                        .border(px(0.5))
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
                                                                body = body.child(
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
                                                            let model_effort = [task.model.clone(), task.thinking.clone()]
                                                                .into_iter()
                                                                .filter(|s| !s.trim().is_empty())
                                                                .collect::<Vec<_>>()
                                                                .join(" · ");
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
                                                            let mut row = div()
                                                                .flex()
                                                                .gap_2()
                                                                .text_size(px(12.))
                                                                .items_center()
                                                                .child(
                                                                    div().flex_none().text_color(th.muted).child(format!("{num:02}")),
                                                                )
                                                                .child(
                                                                    div()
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
                                                                        ),
                                                                );
                                                            if !meta.is_empty() {
                                                                row = row.child(
                                                                    div().flex_none().text_color(th.muted).child(meta.clone()),
                                                                );
                                                            }
                                                            if !model_effort.is_empty() {
                                                                row = row.child(
                                                                    div().flex_none().text_color(th.muted).child(model_effort.clone()),
                                                                );
                                                            }
                                                            row = row.child(
                                                                div().flex_none().text_color(th.muted).child(state_label.clone()),
                                                            );
                                                            if !duration.is_empty() {
                                                                row = row.child(
                                                                    div().flex_none().text_color(th.muted).child(duration.clone()),
                                                                );
                                                            }
                                                            if running && !task.detached && !detach_tool.is_empty() {
                                                                row = row.child(
                                                                    div()
                                                                        .id(("dock-subagent-detach", ix))
                                                                        .flex_none()
                                                                        .cursor_pointer()
                                                                        .px(px(6.))
                                                                        .py(px(2.))
                                                                        .rounded(px(6.))
                                                                        .border(px(0.5))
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
                                                                        .border(px(0.5))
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
                                            let _ = active;
                                            out.child(
                                                div()
                                                    .id(match kind_owned.as_str() {
                                                        "goal" => "dock-pill-goal",
                                                        "plan" => "dock-pill-plan",
                                                        "bash" => "dock-pill-bash",
                                                        "subagent" => "dock-pill-subagent",
                                                        _ => "dock-pill-todos",
                                                    })
                                                    .aria_toggled(if active {
                                                        Toggled::True
                                                    } else {
                                                        Toggled::False
                                                    })
                                                    .flex_none()
                                                    .rounded(px(10.))
                                                    .border(px(0.5))
                                                    .border_color(th.line)
                                                    .bg(if active { th.accent_soft } else { th.hover })
                                                    .px(px(8.))
                                                    .py(px(2.))
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .cursor_pointer()
                                                    .text_size(px(12.))
                                                    .text_color(th.text)
                                                    .child(label)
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
                                                Some("active") => "进行中",
                                                Some("paused") => "已暂停",
                                                Some("blocked") => "受阻",
                                                Some("complete") => "已完成",
                                                _ => "",
                                            };
                                            let label = if st_label.is_empty() {
                                                "目标".to_string()
                                            } else {
                                                format!("目标 · {st_label}")
                                            };
                                            bar = pill(bar, "goal", label, self.dock_panel.as_deref() == Some("goal"));
                                        }
                                        if plan_visible {
                                            bar = pill(bar, "plan", "计划".to_string(), self.dock_panel.as_deref() == Some("plan"));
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
                                                "子智能体".to_string()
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
                                        out.child(bar)
                                    },
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .px(px(16.))
                                        .pt(px(
                                            if self.goal_text.is_some()
                                                || !self.todo_items.is_empty()
                                            {
                                                4.0
                                            } else {
                                                7.0
                                            },
                                        ))
                                        .pb(px(14.))
                                        .child(composer_card),
                                ),
                        ),
                )
                .into_any_element()
        };
        content_main
    }
}
