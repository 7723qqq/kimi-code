//! Desktop root render (apps/desktop/src/renderer/components/DesktopRoot.rs).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use super::RenderPrepared::{ChatPrepared, MainPrepared};

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_sync_window(window, cx);
        let th = theme_for_scheme(&self.theme_scheme);
        if !self.onboarded && !self.backend.is_empty() {
            return self.onboarding_page(th, cx);
        }
        self.render_apply_window_mode(window);
        self.render_reset_inputs(window, cx);
        let base_text_style = window.text_style();
        let selected_title = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| s.title.clone())
            .unwrap_or_default();
        let selected_ws = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| {
                if s.workspace_root.is_empty() {
                    path_basename(&s.cwd)
                } else {
                    path_basename(&s.workspace_root)
                }
            })
            .unwrap_or_default();
        let signed_in_ui = self.auth_signed_in == Some(true);
        let username = if signed_in_ui {
            if self.auth_nickname.is_empty() {
                t(self.locale(), "sidebar.default_user_name").to_string()
            } else {
                self.auth_nickname.clone()
            }
        } else {
            t(self.locale(), "sidebar.not_signed_in").to_string()
        };
        let initial = username.chars().next().unwrap_or('U').to_uppercase().to_string();

        if !self.sidebar_tabs_enabled() {
            self.side_tab = SideTab::Running;
        }
        let scroll_rows = self.render_sidebar_rows(th, cx);
        let chat = self.render_chat_prepared(th, &base_text_style, window, cx);
        let ChatPrepared { is_mobile, agent_tabs_el, turn_rows, toc_el } = chat;
        let main = self.render_main_prepared(th, &base_text_style, window, cx, is_mobile, agent_tabs_el, turn_rows, toc_el);
        let MainPrepared {
            vw, vh, side_w, panel_w, narrow_header, show_empty_state, show_loading,
            content_main, is_maximized, titlebar_menus,
            session_menu_card, openin_menu_card, find_bar, search_overlay, help_overlay,
            panel_files_el, bottom_terminal_el, panel_browser_el, panel_changes_el,
            panel_sidechat_el, panel_context_el, panel_settings_el, panel_file_el,
            panel_turndiff_el, panel_compaction_el, panel_agent_el, media_viewer_el,
            screenshot_overlay_el, mobile_topbar_el, mobile_switcher_el, mobile_settings_el,
        } = main;
        let drop_tx = self.cmd_tx.clone();
        div()
            .track_focus(&self.root_focus)
            .id("desktop-root")
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _window, cx| {
                for p in paths.paths() {
                    this.uploads_in_flight += 1;
                    let _ = drop_tx.send(UiCmd::UploadFile(p.to_string_lossy().to_string()));
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    Desktop::render_root_mouse_down(this, cx);
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(th.bg)
            .font_family(ui_font_name())
            .text_color(th.text)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                Desktop::render_mouse_move(this, ev, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, window, cx| {
                    Desktop::render_mouse_up(this, ev, window, cx);
                }),
            )
            .on_key_up(cx.listener(|this, ev: &KeyUpEvent, window, cx| {
                Desktop::render_key_up(this, ev, window, cx);
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                Desktop::render_key_down(this, ev, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pt(px(TITLEBAR_H))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .w_full()
                            .h_full()
                            .when(!self.sidebar_collapsed && !is_mobile, |row| {
                                row.child(
                                    div()
                                        .relative()
                                        .flex()
                                        .flex_col()
                                        .w(px(side_w))
                                        .flex_none()
                                        .h_full()
                                        .bg(th.sidebar_bg)
                                        .border_r(px(0.5))
                                        .border_color(th.line)
                                        .child(
                                            div()
                                                .px(px(8.))
                                                .pt(px(8.))
                                                .pb(px(4.))
                                                .flex_none()
                                                .child(
                                                    div()
                                                        .id("new-session")
                                                        .w_full()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .px(px(8.))
                                                        .py(px(8.))
                                                        .rounded(px(6.))
                                                        .hover(|d| d.bg(th.hover))
                                                        .cursor_pointer()
                                                        .group("sidebar-new-group")
                                                        .child(div().text_size(px(15.)).text_color(th.text).child("✎"))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(th.text)
                                                                .child(t(self.locale(), "hdr.new_session")),
                                                        )
                                                        .child(
                                                            div()
                                                                .ml_auto()
                                                                .h(px(18.))
                                                                .min_w(px(18.))
                                                                .px(px(5.))
                                                                .border(px(0.5))
                                                                .border_color(th.line)
                                                                .rounded(px(4.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .opacity(0.)
                                                                .group_hover("sidebar-new-group", |d| d.opacity(1.))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.))
                                                                        .line_height(px(18.))
                                                                        .text_color(th.faint)
                                                                        .child(self.menu_accel_label("newSession", "mod+n")),
                                                                ),
                                                        )
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|this, _ev, _w, cx| {
                                                                let _ = this.cmd_tx.send(UiCmd::NewSession(
                                                                    this.swarm_on,
                                                                    this.tower_on,
                                                                    this.new_session_worktree_request(),
                                                                ));
                                                                this.status = "创建会话…".into();
                                                                cx.notify();
                                                            }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .id("sidebar-search")
                                                        .w_full()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .px(px(8.))
                                                        .py(px(8.))
                                                        .rounded(px(6.))
                                                        .hover(|d| d.bg(th.hover))
                                                        .cursor_pointer()
                                                        .group("sidebar-search-group")
                                                        .child(div().text_size(px(14.)).text_color(th.muted).child("⌕"))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(th.text)
                                                                .child(t(self.locale(), "hdr.search")),
                                                        )
                                                        .child(
                                                            div()
                                                                .ml_auto()
                                                                .h(px(18.))
                                                                .min_w(px(18.))
                                                                .px(px(5.))
                                                                .border(px(0.5))
                                                                .border_color(th.line)
                                                                .rounded(px(4.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .opacity(0.)
                                                                .group_hover("sidebar-search-group", |d| d.opacity(1.))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.))
                                                                        .line_height(px(18.))
                                                                        .text_color(th.faint)
                                                                        .child(self.menu_accel_label("searchSessions", "mod+k")),
                                                                ),
                                                        )
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|this, _ev, window, cx| {
                                                                this.search_open = true;
                                                                this.search_query = String::new();
                                                                this.search_selected = 0;
                                                                let input = this.search_input.clone();
                                                                input.update(cx, |state, cx| {
                                                                    state.set_value(
                                                                        "", window, cx,
                                                                    );
                                                                    state.focus(window, cx);
                                                                });
                                                                cx.notify();
                                                            }),
                                                        ),
                                                ),
                                        )
                                        .when(self.sidebar_tabs_enabled(), |d| {
                                            d.child(
                                                div()
                                                    .px(px(8.))
                                                    .pt(px(8.))
                                                    .flex_none()
                                                    .child(
                                                        div()
                                                            .p(px(2.))
                                                            .flex()
                                                            .flex_row()
                                                            .gap(px(2.))
                                                            .rounded(px(8.))
                                                            .bg(th.sunken)
                                                            .border(px(0.5))
                                                            .border_color(th.line)
                                                            .child(tab_btn(
                                                                t(self.locale(), "sidebar.tab_open"),
                                                                SideTab::Running,
                                                                0,
                                                                th,
                                                                self,
                                                                cx,
                                                            ))
                                                            .child(tab_btn(
                                                                t(self.locale(), "sidebar.tab_done"),
                                                                SideTab::Done,
                                                                1,
                                                                th,
                                                                self,
                                                                cx,
                                                            ))
                                                            .child(tab_btn(
                                                                t(self.locale(), "sidebar.tab_workspaces"),
                                                                SideTab::Projects,
                                                                2,
                                                                th,
                                                                self,
                                                                cx,
                                                            )),
                                                    ),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("session-scroll")
                                                .relative()
                                                .flex_1()
                                                .min_h_0()
                                                .overflow_y_scroll()
                                                .scrollbar_width(px(SCROLLBAR_W))
                                                .track_scroll(&self.sessions_scroll)
                                                .flex()
                                                .flex_col()
                                                .px(px(8.))
                                                .pb(px(12.))
                                                .children(scroll_rows)
                                                .when(
                                                    self.show_view_menu
                                                        && self.side_tab != SideTab::Projects,
                                                    |sbox| {
                                                        let make_view_item = |label: &'static str,
                                                                                 active: bool,
                                                                                 flat: bool,
                                                                                 ix: usize,
                                                                                 cx: &mut Context<Self>| {
                                                            div()
                                                                .id(("view-menu-item", ix))
                                                                .h(px(32.))
                                                                .px(px(12.))
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .w(px(16.))
                                                                        .flex_none()
                                                                        .text_size(px(12.))
                                                                        .text_color(th.accent)
                                                                        .child(if active {
                                                                            "✓"
                                                                        } else {
                                                                            ""
                                                                        }),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                        .child(label),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _ev, _w, cx| {
                                                                            this.list_mode_flat =
                                                                                flat;
                                                                            this.sessions_section_collapsed =
                                                                                false;
                                                                            this.show_view_menu =
                                                                                false;
                                                                            this.save_ui_state();
                                                                            this.ui_pref_note_view_state();
                                                                            cx.notify();
                                                                        },
                                                                    ),
                                                                )
                                                                .into_any_element()
                                                        };
                                                        sbox.child(
                                                            div()
                                                                .id("view-menu")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|_this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                    }),
                                                                )
                                                                .absolute()
                                                                .right(px(8.))
                                                                .top(px(36.))
                                                                .w(px(176.))
                                                                .rounded(px(10.))
                                                                .bg(th.raised)
                                                                .border(px(0.5))
                                                                .border_color(th.line)
                                                                .shadow(vec![BoxShadow {
                                                                    color: hsla(
                                                                        0.0, 0.0, 0.0, 0.08,
                                                                    ),
                                                                    offset: point(
                                                                        px(0.0),
                                                                        px(8.0),
                                                                    ),
                                                                    blur_radius: px(24.0),
                                                                    spread_radius: px(-6.0),
                                                                    inset: false,
                                                                }])
                                                                .flex()
                                                                .flex_col()
                                                                .py(px(4.))
                                                                .child(make_view_item(
                                                                    t(self.locale(), "sidebar.view_grouped"),
                                                                    !self.list_mode_flat,
                                                                    false,
                                                                    0,
                                                                    cx,
                                                                ))
                                                                .child(make_view_item(
                                                                    t(self.locale(), "sidebar.view_flat"),
                                                                    self.list_mode_flat,
                                                                    true,
                                                                    1,
                                                                    cx,
                                                                )),
                                                        )
                                                    },
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .relative()
                                                .border_t(px(0.5))
                                                .border_color(th.line)
                                                .pl(px(8.))
                                                .pr(px(11.))
                                                .pt(px(8.))
                                                .pb(px(8.))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .id("user-menu-trigger")
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .rounded(px(6.))
                                                                .hover(|d| d.bg(th.hover))
                                                                .when(self.show_user_menu, |d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child(
                                                                    div()
                                                                        .w(px(24.))
                                                                        .h(px(24.))
                                                                        .rounded_full()
                                                                        .bg(th.surface)
                                                                        .border_1()
                                                                        .border_color(th.line)
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(11.))
                                                                                .font_weight(FontWeight::MEDIUM)
                                                                                .text_color(th.muted)
                                                                                .child(if signed_in_ui {
                                                                                    initial.clone()
                                                                                } else {
                                                                                    "👤".to_string()
                                                                                }),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .flex()
                                                                        .flex_col()
                                                                        .child(
                                                                            div()
                                                                                .truncate()
                                                                                .text_size(px(13.))
                                                                                .text_color(th.text)
                                                                                .child(username.clone()),
                                                                        )
                                                                        .when(
                                                                            signed_in_ui
                                                                                && !self.auth_level_name.is_empty(),
                                                                            |col| {
                                                                                col.child(
                                                                                    div()
                                                                                        .truncate()
                                                                                        .text_size(px(11.))
                                                                                        .text_color(th.faint)
                                                                                        .child(self.auth_level_name.clone()),
                                                                                )
                                                                            },
                                                                        ),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.show_user_menu =
                                                                            !this.show_user_menu;
                                                                        if this.show_user_menu {
                                                                            let _ = this
                                                                                .cmd_tx
                                                                                .send(UiCmd::FetchUserInfo);
                                                                            if this.auth_signed_in
                                                                                == Some(true)
                                                                            {
                                                                                this.managed_reload(cx);
                                                                            }
                                                                        }
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("settings-btn")
                                                                .w(px(26.))
                                                                .h(px(26.))
                                                                .rounded(px(6.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(14.))
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child("⚙")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.panel_open = true;
                                                                        this.panel_page = PanelPage::Settings;
                                                                        this.settings_section = "general".to_string();
                                                                        this.settings_error = None;
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        ),
                                                )
                                                .when(self.show_user_menu, |d| {
                                                    let mut pop = div()
                                                        .id("user-menu-pop")
                                                        .absolute()
                                                        .left(px(8.))
                                                        .right(px(8.))
                                                        .bottom(px(56.))
                                                        .rounded(px(10.))
                                                        .bg(th.raised)
                                                        .border(px(0.5))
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
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|_this, _ev, _w, cx| {
                                                                cx.stop_propagation();
                                                            }),
                                                        );
                                                    for el in self.managed_ws_section_el(th, cx) {
                                                        pop = pop.child(el);
                                                    }
                                                    if signed_in_ui && self.auth_is_free {
                                                        pop = pop.child(
                                                            div()
                                                                .id("user-menu-upgrade")
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                        .child(t(
                                                                            self.locale(),
                                                                            "sidebar.upgrade_membership",
                                                                        )),
                                                                )
                                                                .child(div().flex_1())
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.))
                                                                        .text_color(th.muted)
                                                                        .child("↗"),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.show_user_menu = false;
                                                                        open_url(
                                                                            "https://www.kimi.com/code?from=kimi_code_desktop",
                                                                        );
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        );
                                                    }
                                                    if signed_in_ui {
                                                        pop = pop.child(
                                                            div().h(px(0.5)).mx(px(8.)).my(px(4.)).bg(th.line),
                                                        );
                                                    }
                                                    pop = pop.child(
                                                        div()
                                                            .px(px(12.))
                                                            .pt(px(6.))
                                                            .pb(px(2.))
                                                            .text_size(px(11.))
                                                            .text_color(th.faint)
                                                            .child(t(self.locale(), "theme.appearance")),
                                                    );
                                                    for (ti, (scheme, key)) in [
                                                        ("light", "theme.light"),
                                                        ("dark", "theme.dark"),
                                                        ("system", "theme.system"),
                                                    ]
                                                    .iter()
                                                    .enumerate()
                                                    {
                                                        let active = self.theme_scheme == *scheme;
                                                        let scheme_owned = scheme.to_string();
                                                        pop = pop.child(
                                                            div()
                                                                .id(("user-menu-theme", ti))
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .w(px(16.))
                                                                        .flex_none()
                                                                        .text_size(px(12.))
                                                                        .text_color(th.accent)
                                                                        .child(if active { "✓" } else { "" }),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                        .child(t(self.locale(), key)),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.theme_scheme =
                                                                            scheme_owned.clone();
                                                                        this.save_ui_state();
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        );
                                                    }
                                                    pop = pop.child(
                                                        div()
                                                            .px(px(12.))
                                                            .pt(px(6.))
                                                            .pb(px(2.))
                                                            .text_size(px(11.))
                                                            .text_color(th.faint)
                                                            .child(t(self.locale(), "sidebar.language")),
                                                    );
                                                    for (li, (code, label)) in
                                                        [("en", "English"), ("zh", "简体中文")]
                                                            .iter()
                                                            .enumerate()
                                                    {
                                                        let active = self.ui_locale == *code;
                                                        let code_owned = code.to_string();
                                                        pop = pop.child(
                                                            div()
                                                                .id(("user-menu-language", li))
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .w(px(16.))
                                                                        .flex_none()
                                                                        .text_size(px(12.))
                                                                        .text_color(th.accent)
                                                                        .child(if active { "✓" } else { "" }),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                        .child(label.to_string()),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.apply_ui_locale(&code_owned, cx);
                                                                    }),
                                                                ),
                                                        );
                                                    }
                                                    pop = pop.child(
                                                        div()
                                                            .id("user-menu-settings")
                                                            .h(px(28.))
                                                            .px(px(12.))
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .cursor_pointer()
                                                            .hover(|d| d.bg(th.hover))
                                                            .child(
                                                                div()
                                                                    .text_size(px(13.))
                                                                    .text_color(th.text)
                                                                    .child(
                                                                        t(self.locale(), "settings.title"),
                                                                    ),
                                                            )
                                                            .child(div().flex_1())
                                                            .child(
                                                                div()
                                                                    .text_size(px(11.))
                                                                    .text_color(th.faint)
                                                                    .child(self.menu_accel_label(
                                                                        "openSettings",
                                                                        "mod+,",
                                                                    )),
                                                            )
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                cx.listener(|this, _ev, _w, cx| {
                                                                    cx.stop_propagation();
                                                                    this.show_user_menu = false;
                                                                    this.panel_open = true;
                                                                    this.panel_page =
                                                                        PanelPage::Settings;
                                                                    this.settings_section =
                                                                        "general".to_string();
                                                                    this.settings_error = None;
                                                                    cx.notify();
                                                                }),
                                                            ),
                                                    );
                                                    if signed_in_ui {
                                                        pop = pop.child(
                                                            div().h(px(0.5)).mx(px(8.)).my(px(4.)).bg(th.line),
                                                        );
                                                        let logout_label: &'static str =
                                                            if self.logout_pending {
                                                                t(
                                                                    self.locale(),
                                                                    "sidebar.logout_confirm_message",
                                                                )
                                                            } else {
                                                                t(self.locale(), "sidebar.sign_out")
                                                            };
                                                        pop = pop.child(
                                                            div()
                                                                .id("user-menu-logout")
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .flex()
                                                                .items_center()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                        .child(logout_label),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        if !this.logout_pending {
                                                                            this.logout_pending = true;
                                                                            cx.notify();
                                                                        } else {
                                                                            this.logout_pending = false;
                                                                            this.show_user_menu = false;
                                                                            this.settings_act(
                                                                                "account",
                                                                                "POST",
                                                                                "/api/v1/oauth/logout".into(),
                                                                                Some(json!({})),
                                                                                cx,
                                                                            );
                                                                        }
                                                                    }),
                                                                ),
                                                        );
                                                    } else {
                                                        pop = pop.child(
                                                            div().h(px(0.5)).mx(px(8.)).my(px(4.)).bg(th.line),
                                                        );
                                                        pop = pop.child(
                                                            div()
                                                                .id("user-menu-login")
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .flex()
                                                                .items_center()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                        .child(
                                                                            div()
                                                                                .text_color(th.accent)
                                                                                .child(t(
                                                                                    self.locale(),
                                                                                    "sidebar.sign_in",
                                                                                )),
                                                                        ),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.show_user_menu = false;
                                                                        this.start_login_flow(None, cx);
                                                                    }),
                                                                ),
                                                        );
                                                    }
                                                    d.child(pop)
                                                }),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .relative()
                                    .when(is_mobile, |col| {
                                        col.child(
                                            mobile_topbar_el
                                                .unwrap_or_else(|| div().into_any_element()),
                                        )
                                    })
                                    .when(show_empty_state, |col| {
                                        col.child(
                                            div()
                                                .id("empty-drag")
                                                .h(px(PANEL_HEAD_H))
                                                .w_full()
                                                .flex_none()
                                                .window_control_area(WindowControlArea::Drag)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|_this, _ev, window, _cx| {
                                                        window.start_window_move();
                                                    }),
                                                ),
                                        )
                                    })
                                    .when(!show_empty_state, |col| {
                                        col.child(
                                            div()
                                                .h(px(PANEL_HEAD_H))
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .gap(px(14.))
                                                .px(px(16.))
                                                .when(!self.panel_open, |d| d.pr(px(45.)))
                                                .border_b(px(0.5))
                                                .border_color(th.line)
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.))
                                                        .min_w_0()
                                                        .when(!narrow_header, |d| d.max_w(relative(0.46)))
                                                        .when(self.dev_mode, |d| {
                                                            d.child(
                                                                div()
                                                                    .h(px(22.))
                                                                    .px(px(9.))
                                                                    .flex_none()
                                                                    .rounded_full()
                                                                    .border(px(0.5))
                                                                    .border_color(th.warning_bd)
                                                                    .bg(th.warning_soft)
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(12.))
                                                                            .font_weight(FontWeight::MEDIUM)
                                                                            .text_color(th.warning)
                                                                            .child("DEV"),
                                                                    ),
                                                            )
                                                        })
                                                        .when(!narrow_header && !selected_ws.is_empty(), |d| {
                                                            d.child(
                                                                div()
                                                                    .truncate()
                                                                    .text_size(px(14.))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(th.muted)
                                                                    .child(selected_ws.clone()),
                                                            )
                                                        })
                                                        .when(
                                                            !narrow_header
                                                                && !selected_ws.is_empty()
                                                                && (!selected_title.is_empty() || self.renaming),
                                                            |d| {
                                                                d.child(
                                                                    div()
                                                                        .text_size(px(14.))
                                                                        .text_color(th.faint)
                                                                        .child("/"),
                                                                )
                                                            },
                                                        )
                                                        .when(self.renaming, |d| {
                                                            d.child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .w(px(220.))
                                                                    .flex_none()
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .child(
                                                                                Textarea::new(&self.rename_input)
                                                                                    .appearance(false)
                                                                                    .bordered(false)
                                                                                    .w_full(),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id("rename-ok")
                                                                            .w(px(24.))
                                                                            .h(px(24.))
                                                                            .rounded(px(6.))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .flex_none()
                                                                            .text_size(px(13.))
                                                                            .text_color(th.muted)
                                                                            .hover(|d| d.bg(th.hover))
                                                                            .cursor_pointer()
                                                                            .child("✓")
                                                                            .on_mouse_down(
                                                                                MouseButton::Left,
                                                                                cx.listener(|this, _ev, _w, cx| {
                                                                                    this.commit_rename(cx);
                                                                                }),
                                                                            ),
                                                                    ),
                                                            )
                                                        })
                                                        .when(!self.renaming, |d| {
                                                            d.child(
                                                                div()
                                                                    .min_w_0()
                                                                    .truncate()
                                                                    .text_size(px(14.))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(th.text)
                                                                    .child(selected_title.clone()),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .id("session-menu-btn")
                                                        .w(px(24.))
                                                        .h(px(24.))
                                                        .rounded(px(6.))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .flex_none()
                                                        .text_size(px(14.))
                                                        .line_height(px(24.))
                                                        .text_color(th.muted)
                                                        .when(self.show_session_menu, |d| d.bg(th.well))
                                                        .hover(|d| d.bg(th.hover))
                                                        .cursor_pointer()
                                                        .child("⋯")
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|this, _ev, _w, cx| {
                                                                cx.stop_propagation();
                                                                this.show_session_menu =
                                                                    !this.show_session_menu;
                                                                cx.notify();
                                                            }),
                                                        ),
                                                )
                                                .child(div().flex_1())
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1()
                                                        .flex_none()
                                                        .when(!self.open_apps.is_empty(), |group| {
                                                            group.child(
                                                                div()
                                                                    .id("open-in-btn")
                                                                    .h(px(26.))
                                                                    .px(px(8.))
                                                                    .rounded(px(6.))
                                                                    .border(px(0.5))
                                                                    .border_color(th.line)
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .flex_none()
                                                                    .text_size(px(13.))
                                                                    .text_color(th.muted)
                                                                    .hover(|d| d.bg(th.hover))
                                                                    .cursor_pointer()
                                                                    .child(format!(
                                                                        "{} ⌄",
                                                                        open_app_label(
                                                                            &self.open_apps[0]
                                                                        )
                                                                    ))
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        cx.listener(|this, _ev, _w, cx| {
                                                                            cx.stop_propagation();
                                                                            this.show_openin_menu =
                                                                                !this.show_openin_menu;
                                                                            cx.notify();
                                                                        }),
                                                                    ),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .id("session-reload-btn")
                                                                .w(px(26.))
                                                                .h(px(26.))
                                                                .rounded(px(6.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(13.))
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child("⟳")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        if let Some(id) = this.selected.clone() {
                                                                            this.open_session(id, cx);
                                                                        }
                                                                    }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("session-info-btn")
                                                                .w(px(26.))
                                                                .h(px(26.))
                                                                .rounded(px(6.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(14.))
                                                                .text_color(th.muted)
                                                                .when(self.panel_open, |d| d.bg(th.well))
                                                                .hover(|d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child("ⓘ")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.panel_open =
                                                                            !this.panel_open;
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("terminal-btn")
                                                                .w(px(26.))
                                                                .h(px(26.))
                                                                .rounded(px(6.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(12.))
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child("❯_")
                                                                .when(
                                                                    self.panel_open
                                                                        && self.panel_page
                                                                            == PanelPage::Terminal,
                                                                    |d| d.bg(th.well),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        if this.panel_open
                                                                            && this.panel_page
                                                                                == PanelPage::Terminal
                                                                        {
                                                                            this.panel_open = false;
                                                                        } else {
                                                                            this.panel_open = true;
                                                                            this.panel_page =
                                                                                PanelPage::Terminal;
                                                                        }
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        ),
                                                ),
                                        )
                                    })

                                    .child(
                                        div()
                                            .relative()
                                            .flex_1()
                                            .min_h_0()
                                            .child(content_main),
                                    )
                                    .when(self.terminal_bottom_open(), |col| {
                                        col.child(
                                            bottom_terminal_el
                                                .unwrap_or_else(|| div().into_any_element()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("panel-toggle")
                                            .absolute()
                                            .top(px(11.))
                                            .right(px(11.))
                                            .w(px(26.))
                                            .h(px(26.))
                                            .rounded(px(6.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.))
                                            .text_color(th.muted)
                                            .when(self.panel_open, |d| d.bg(th.well))
                                            .hover(|d| d.bg(th.hover))
                                            .cursor_pointer()
                                            .child("◧")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    this.panel_open = !this.panel_open;
                                                    cx.notify();
                                                }),
                                            ),
                                    )
                                    .when(self.show_session_menu && self.selected.is_some(), |col| {
                                        col.child(session_menu_card)
                                    })
                                    .when(self.show_openin_menu && !self.open_apps.is_empty(), |col| {
                                        col.child(openin_menu_card)
                                    })
                                    .when(self.find_open, |col| {
                                        col.child(find_bar)
                                    })
                                    .when(self.search_open, |col| {
                                        col.child(search_overlay)
                                    })
                                    .when(self.help_open, |col| {
                                        col.child(help_overlay)
                                    })
                            )
                            .when(self.panel_open && !is_mobile, |row| {
                                row.child(
                                    div()
                                        .relative()
                                        .flex()
                                        .flex_col()
                                        .w(px(panel_w))
                                        .flex_none()
                                        .h_full()
                                        .bg(th.bg)
                                        .border_l(px(0.5))
                                        .border_color(th.line)
                                        .child(
                                            div()
                                                .relative()
                                                .h(px(48.))
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .pl(px(8.))
                                                .pr(px(16.))
                                                .border_b(px(0.5))
                                                .border_color(th.line)
                                                .child(
                                                    div()
                                                        .id("panel-tabs-row")
                                                        .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<usize>, _w, cx| {
                                                            let len = this.panel_tabs.len();
                                                            if len == 0 {
                                                                return;
                                                            }
                                                            let src = *ev.drag(cx);
                                                            if src >= len {
                                                                return;
                                                            }
                                                            let pos = ev.event.position;
                                                            let left = ev.bounds.origin.x;
                                                            let right = left + ev.bounds.size.width;
                                                            if pos.x < left {
                                                                this.panel_tab_drop_ix = Some(0);
                                                            } else if pos.x > right {
                                                                this.panel_tab_drop_ix = Some(len - 1);
                                                            }
                                                        }))
                                                        .on_drop(cx.listener(|this, src: &usize, _w, cx| {
                                                            let target = this.panel_tab_drop_ix.take();
                                                            let src = *src;
                                                            let len = this.panel_tabs.len();
                                                            let Some(target) = target else {
                                                                return;
                                                            };
                                                            if src >= len {
                                                                return;
                                                            }
                                                            let to = target.min(len - 1);
                                                            if to == src {
                                                                return;
                                                            }
                                                            let tab = this.panel_tabs.remove(src);
                                                            this.panel_tabs.insert(to, tab);
                                                            this.panel_active_tab = match this.panel_active_tab {
                                                                Some(a) if a == src => Some(to),
                                                                Some(a) if src < a && to >= a => Some(a - 1),
                                                                Some(a) if src > a && to <= a => Some(a + 1),
                                                                other => other,
                                                            };
                                                            this.panel_sync_page();
                                                            this.capture_panel_snapshot();
                                                            cx.notify();
                                                        }))
                                                        .flex()
                                                        .items_center()
                                                        .gap_1()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .when(self.panel_tabs.is_empty(), |row| {
                                                            row.child(
                                                                div()
                                                                    .id("panel-tab-preview")
                                                                    .h(px(28.))
                                                                    .max_w(px(168.))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .px(px(8.))
                                                                    .rounded(px(8.))
                                                                    .bg(th.panel_tab_selected)
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(13.))
                                                                            .text_color(th.text)
                                                                            .child(self.panel_tab_title()),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id("panel-tab-close")
                                                                            .w(px(18.))
                                                                            .h(px(18.))
                                                                            .rounded(px(4.))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .flex_none()
                                                                            .text_size(px(11.))
                                                                            .text_color(th.muted)
                                                                            .hover(|d| d.bg(th.hover))
                                                                            .cursor_pointer()
                                                                            .child("✕")
                                                                            .on_mouse_down(
                                                                                MouseButton::Left,
                                                                                cx.listener(|this, _ev, _w, cx| {
                                                                                    this.panel_page =
                                                                                        PanelPage::Launcher;
                                                                                    this.panel_open = false;
                                                                                    this.panel_expanded = false;
                                                                                    this.terminal_focused = false;
                                                                                    cx.notify();
                                                                                }),
                                                                            ),
                                                                    ),
                                                            )
                                                        })
                                                        .when(!self.panel_tabs.is_empty(), |row| {
                                                            row.children(
                                                                self.panel_tabs
                                                                    .iter()
                                                                    .enumerate()
                                                                    .map(|(ix, tab)| {
                                                                        let title = self.panel_tab_title_for(tab);
                                                                        let ghost_title = title.clone();
                                                                        let is_active =
                                                                            self.panel_active_tab == Some(ix);
                                                                        div()
                                                                            .id(("panel-tab", ix))
                                                                            .role(Role::Tab)
                                                                            .aria_selected(is_active)
                                                                            .h(px(28.))
                                                                            .max_w(px(168.))
                                                                            .flex_none()
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap_1()
                                                                            .px(px(8.))
                                                                            .rounded(px(8.))
                                                                            .bg(if is_active {
                                                                                th.panel_tab_selected
                                                                            } else {
                                                                                th.hover
                                                                            })
                                                                            .cursor_pointer()
                                                                            .child(
                                                                                div()
                                                                                    .text_size(px(13.))
                                                                                    .text_color(
                                                                                        if is_active {
                                                                                            th.text
                                                                                        } else {
                                                                                            th.muted
                                                                                        },
                                                                                    )
                                                                                    .child(title),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .id(("panel-tab-close", ix))
                                                                                    .w(px(18.))
                                                                                    .h(px(18.))
                                                                                    .rounded(px(4.))
                                                                                    .flex()
                                                                                    .items_center()
                                                                                    .justify_center()
                                                                                    .flex_none()
                                                                                    .text_size(px(11.))
                                                                                    .text_color(th.muted)
                                                                                    .hover(|d| d.bg(th.hover))
                                                                                    .cursor_pointer()
                                                                                    .child("✕")
                                                                                    .on_mouse_down(
                                                                                        MouseButton::Left,
                                                                                        cx.listener(move |this, _ev, _w, cx| {
                                                                                            this.close_panel_tab(ix);
                                                                                            cx.notify();
                                                                                        }),
                                                                                    ),
                                                                            )
                                                                            .on_mouse_down(
                                                                                MouseButton::Left,
                                                                                cx.listener(move |this, _ev, _w, cx| {
                                                                                    this.panel_keyed_save_active(Some(cx)); this.panel_active_tab = Some(ix);
                                                                                    this.panel_open = true;
                                                                                    this.panel_sync_page(); this.panel_keyed_restore_active(true);
                                                                                    this.panel_ctx_menu = None;
                                                                                    this.panel_add_open = false;
                                                                                    this.terminal_focused = false;
                                                                                    this.capture_panel_snapshot();
                                                                                    cx.notify();
                                                                                }),
                                                                            )
                                                                            .on_mouse_down(
                                                                                MouseButton::Right,
                                                                                cx.listener(move |this, _ev, _w, cx| {
                                                                                    this.panel_ctx_menu = Some(ix);
                                                                                    this.panel_add_open = false;
                                                                                    cx.notify();
                                                                                }),
                                                                            )
                                                                            .on_drag(
                                                                                ix,
                                                                                move |_ix, _offset, _window, cx| {
                                                                                    cx.new(|_| PanelTabGhost {
                                                                                        title: ghost_title.clone(),
                                                                                    })
                                                                                },
                                                                            )
                                                                            .on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<usize>, _w, cx| {
                                                                                let src = *ev.drag(cx);
                                                                                if ix == src || src >= this.panel_tabs.len() {
                                                                                    return;
                                                                                }
                                                                                let pos = ev.event.position;
                                                                                let left = ev.bounds.origin.x;
                                                                                let right = left + ev.bounds.size.width;
                                                                                let half_h = ev.bounds.size.height / 2.0;
                                                                                let top_ok = pos.y >= ev.bounds.origin.y - half_h
                                                                                    && pos.y <= ev.bounds.origin.y
                                                                                        + ev.bounds.size.height
                                                                                        + half_h;
                                                                                if !top_ok || pos.x < left || pos.x >= right {
                                                                                    return;
                                                                                }
                                                                                let before = if src < ix { ix - 1 } else { ix };
                                                                                let center = left + ev.bounds.size.width / 2.0;
                                                                                this.panel_tab_drop_ix = Some(
                                                                                    if pos.x >= center {
                                                                                        before + 1
                                                                                    } else {
                                                                                        before
                                                                                    },
                                                                                );
                                                                            }))
                                                                    })
                                                                    .collect::<Vec<_>>(),
                                                            )
                                                        }),
                                                )
                                                .child(div().flex_1())
                                                .when(
                                                    self.panel_page != PanelPage::Launcher,
                                                    |row| {
                                                        row.child(
                                                            div()
                                                                .id("panel-expand-btn")
                                                                .w(px(26.))
                                                                .h(px(26.))
                                                                .rounded(px(6.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(14.))
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child(if self.panel_expanded {
                                                                    "⤡"
                                                                } else {
                                                                    "⤢"
                                                                })
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.panel_expanded =
                                                                            !this.panel_expanded;
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        )
                                                    },
                                                )
                                                .child(
                                                    div()
                                                        .id("panel-hide-btn")
                                                        .w(px(26.))
                                                        .h(px(26.))
                                                        .rounded(px(6.))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .flex_none()
                                                        .text_size(px(16.))
                                                        .text_color(th.muted)
                                                        .hover(|d| d.bg(th.hover))
                                                        .cursor_pointer()
                                                        .child("»")
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|this, _ev, _w, cx| {
                                                                this.panel_open = false;
                                                                this.panel_expanded = false;
                                                                this.panel_add_open = false;
                                                                this.panel_ctx_menu = None;
                                                                this.terminal_focused = false;
                                                                cx.notify();
                                                            }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .id("panel-add-btn")
                                                        .w(px(26.))
                                                        .h(px(26.))
                                                        .rounded(px(6.))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .flex_none()
                                                        .text_size(px(16.))
                                                        .text_color(th.muted)
                                                        .hover(|d| d.bg(th.hover))
                                                        .cursor_pointer()
                                                        .child("+")
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|this, _ev, _w, cx| {
                                                                cx.stop_propagation();
                                                                this.panel_add_open = !this.panel_add_open;
                                                                this.panel_ctx_menu = None;
                                                                this.terminal_focused = false;
                                                                cx.notify();
                                                            }),
                                                        ),
                                                )
                                                .when(self.panel_add_open, |d| {
                                                    d.child(
                                                        div()
                                                            .id("panel-add-menu")
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                cx.listener(|_this, _ev, _w, cx| {
                                                                    cx.stop_propagation();
                                                                }),
                                                            )
                                                            .absolute()
                                                            .top(px(46.))
                                                            .right(px(8.))
                                                            .w(px(220.))
                                                            .rounded(px(10.))
                                                            .bg(th.raised)
                                                            .border(px(0.5))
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
                                                            .p(px(4.))
                                                            .children(
                                                                [
                                                                    (PanelPage::Changes, "◩"),
                                                                    (PanelPage::Browser, "◎"),
                                                                    (PanelPage::Terminal, "❯_"),
                                                                    (PanelPage::Files, "🗀"),
                                                                    (PanelPage::SideChat, "›"),
                                                                    (PanelPage::Context, "◔"),
                                                                    (PanelPage::Settings, "⚙"),
                                                                ]
                                                                .iter()
                                                                .filter(|(page, _glyph)| {
                                                                    !page.is_singleton()
                                                                        || !self.panel_tabs.iter().any(|tab| tab.page == *page)
                                                                })
                                                                .enumerate()
                                                                .map(|(menu_ix, (page, glyph))| {
                                                                    let page = *page;
                                                                    let label = page.title(self.locale()).to_string();
                                                                    div()
                                                                        .id(("panel-add-menu-item", menu_ix))
                                                                        .h(px(32.))
                                                                        .px(px(12.))
                                                                        .rounded(px(6.))
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_2()
                                                                        .cursor_pointer()
                                                                        .hover(|d| d.bg(th.hover))
                                                                        .child(
                                                                            div()
                                                                                .w(px(16.))
                                                                                .flex_none()
                                                                                .text_center()
                                                                                .text_size(px(14.))
                                                                                .text_color(th.muted)
                                                                                .child(*glyph),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(13.))
                                                                                .text_color(th.text)
                                                                                .child(label),
                                                                        )
                                                                        .on_mouse_down(
                                                                            MouseButton::Left,
                                                                            cx.listener(move |this, _ev, _w, cx| {
                                                                                this.panel_add_open = false;
                                                                                this.open_panel_page(page, cx);
                                                                            }),
                                                                        )
                                                                })
                                                                .collect::<Vec<_>>(),
                                                            ),
                                                    )
                                                })
                                                .when(self.panel_ctx_menu.is_some(), |d| {
                                                    let menu_ix = self.panel_ctx_menu.unwrap_or(0);
                                                    let count = self.panel_tabs.len();
                                                    let locale = self.locale();
                                                    let items: [(&str, bool, i32); 4] = [
                                                        (t(locale, "panel.closeTab"), false, 0),
                                                        (
                                                            t(locale, "panel.closeOthers"),
                                                            count <= 1,
                                                            1,
                                                        ),
                                                        (
                                                            t(locale, "panel.closeToRight"),
                                                            menu_ix + 1 >= count,
                                                            2,
                                                        ),
                                                        (t(locale, "panel.closeAll"), false, 3),
                                                    ];
                                                    d.child(
                                                        div()
                                                            .id("panel-tab-ctx-menu")
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                cx.listener(|_this, _ev, _w, cx| {
                                                                    cx.stop_propagation();
                                                                }),
                                                            )
                                                            .absolute()
                                                            .top(px(46.))
                                                            .left(px(8.))
                                                            .w(px(200.))
                                                            .rounded(px(10.))
                                                            .bg(th.raised)
                                                            .border(px(0.5))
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
                                                            .p(px(4.))
                                                            .children(
                                                                items
                                                                    .iter()
                                                                    .enumerate()
                                                                    .map(|(item_ix, (label, disabled, action))| {
                                                                        let label = label.to_string();
                                                                        let disabled = *disabled;
                                                                        let action = *action;
                                                                        div()
                                                                            .id(("panel-tab-ctx-item", item_ix))
                                                                            .h(px(32.))
                                                                            .px(px(12.))
                                                                            .rounded(px(6.))
                                                                            .flex()
                                                                            .items_center()
                                                                            .cursor_pointer()
                                                                            .when(!disabled, |row| row.hover(|d| d.bg(th.hover)))
                                                                            .child(
                                                                                div()
                                                                                    .text_size(px(13.))
                                                                                    .text_color(if disabled {
                                                                                        th.faint
                                                                                    } else {
                                                                                        th.text
                                                                                    })
                                                                                    .child(label),
                                                                            )
                                                                            .on_mouse_down(
                                                                                MouseButton::Left,
                                                                                cx.listener(move |this, _ev, _w, cx| {
                                                                                    if disabled {
                                                                                        this.panel_ctx_menu = None;
                                                                                        cx.notify();
                                                                                        return;
                                                                                    }
                                                                                    match action {
                                                                                        0 => this.close_panel_tab(menu_ix),
                                                                                        1 => this.close_other_panel_tabs(menu_ix),
                                                                                        2 => this.close_panel_tabs_to_right(menu_ix),
                                                                                        _ => this.close_all_panel_tabs(),
                                                                                    }
                                                                                    cx.notify();
                                                                                }),
                                                                            )
                                                                    })
                                                                    .collect::<Vec<_>>(),
                                                            ),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_h_0()
                                                .flex()
                                                .flex_col()
                                                .when(self.panel_page == PanelPage::Launcher, |body| {
                                                    let mut list = div()
                                                        .flex_1()
                                                        .w_full()
                                                        .flex()
                                                        .flex_col()
                                                        .justify_center()
                                                        .items_center()
                                                        .py(px(8.));
                                                    let mut col = div()
                                                        .w(px(272.))
                                                        .max_w(relative(0.92))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(12.));
                                                    for (ix, (page, glyph)) in [
                                                        (PanelPage::Changes, "◩"),
                                                        (PanelPage::Browser, "◎"),
                                                        (PanelPage::Terminal, "❯_"),
                                                        (PanelPage::Files, "🗀"),
                                                        (PanelPage::SideChat, "›"),
                                                        (PanelPage::Context, "◔"),
                                                        (PanelPage::Settings, "⚙"),
                                                    ]
                                                    .iter()
                                                    .enumerate()
                                                    {
                                                        let page = *page;
                                                        let glyph = *glyph;
                                                        let label = page.title(self.locale());
                                                        col = col.child(
                                                            div()
                                                                .id(("panel-launcher-item", ix))
                                                                .w_full()
                                                                .h(px(36.))
                                                                .px(px(12.))
                                                                .rounded(px(8.))
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .child(
                                                                    div()
                                                                        .w(px(16.))
                                                                        .flex_none()
                                                                        .text_center()
                                                                        .text_size(px(14.))
                                                                        .text_color(th.muted)
                                                                        .child(glyph),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(14.))
                                                                        .text_color(th.text)
                                                                        .child(label),
                                                                )
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _ev, _w, cx| {
                                                                        this.open_panel_page(page, cx);
                                                                    }),
                                                                ),
                                                        );
                                                    }
                                                    list = list.child(col);
                                                    body.child(list)
                                                })
                                                .when(self.panel_page == PanelPage::Files, |body| {
                                                    body.child(
                                                        panel_files_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Terminal, |body| {
                                                    body.child(div())
                                                })
                                                .when(self.panel_page == PanelPage::Browser, |body| {
                                                    body.child(
                                                        panel_browser_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Changes, |body| {
                                                    body.child(
                                                        panel_changes_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::SideChat, |body| {
                                                    body.child(
                                                        panel_sidechat_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Context, |body| {
                                                    body.child(
                                                        panel_context_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Settings, |body| {
                                                    body.child(
                                                        panel_settings_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::File, |body| {
                                                    body.child(
                                                        panel_file_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::TurnDiff, |body| {
                                                    body.child(
                                                        panel_turndiff_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Compaction, |body| {
                                                    body.child(
                                                        panel_compaction_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::AgentPanel, |body| {
                                                    body.child(
                                                        panel_agent_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                }),
                                        ),
                                )
                            }),
                    ),
            )
            .when(!self.sidebar_collapsed && !is_mobile, |d| {
                d.child(
                    div()
                        .id("sidebar-resize-handle")
                        .absolute()
                        .top(px(40.))
                        .bottom_0()
                        .left(px(side_w - 2.))
                        .w(px(4.))
                        .cursor_col_resize()
                        .group("sidebar-resize-handle-group")
                        .child(
                            div()
                                .w(px(2.))
                                .h_full()
                                .mx_auto()
                                .bg(if self.dragging_sidebar {
                                    th.line_strong
                                } else {
                                    hsla(0.0, 0.0, 0.0, 0.0)
                                })
                                .group_hover("sidebar-resize-handle-group", |d| d.bg(th.selected)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.dragging_sidebar = true;
                                cx.notify();
                            }),
                        ),
                )
            })
            .when(self.panel_open && !self.panel_expanded, |d| {
                d.child(
                    div()
                        .id("panel-resize-handle")
                        .absolute()
                        .top(px(40.))
                        .bottom_0()
                        .left(px(vw - panel_w - 2.))
                        .w(px(4.))
                        .cursor_col_resize()
                        .group("panel-resize-handle-group")
                        .child(
                            div()
                                .w(px(2.))
                                .h_full()
                                .mx_auto()
                                .bg(if self.dragging_panel {
                                    th.line_strong
                                } else {
                                    hsla(0.0, 0.0, 0.0, 0.0)
                                })
                                .group_hover("panel-resize-handle-group", |d| d.bg(th.selected)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.dragging_panel = true;
                                cx.notify();
                            }),
                        ),
                )
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(40.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .bg(th.bg)
                    .border_b(px(0.5))
                    .border_color(th.line)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .pl(px(12.))
                            .flex_none()
                            .child(brand_logo_el(
                                "titlebar-logo",
                                24.,
                                theme_is_dark(&self.theme_scheme),
                                th,
                            ))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(th.text)
                                    .child("Kimi Code"),
                            )
                            .child(
                                div()
                                    .id("titlebar-sidebar-toggle")
                                    .ml(px(8.))
                                    .w(px(26.))
                                    .h(px(26.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_none()
                                    .text_size(px(14.))
                                    .text_color(th.muted)
                                    .hover(|d| d.bg(th.hover))
                                    .cursor_pointer()
                                    .child(if self.sidebar_collapsed { "›" } else { "‹" })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.sidebar_collapsed = !this.sidebar_collapsed;
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .child(div().ml(px(8.)).flex().items_center().gap_1().children(titlebar_menus))
                    .child(self.update_pill_el(th, cx).unwrap_or_else(|| div().into_any_element()))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_this, _ev, window, _cx| {
                                    window.start_window_move();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("caption-min")
                            .w(px(CAPTION_W))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(14.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .window_control_area(WindowControlArea::Min)
                            .child("—"),
                    )
                    .child(
                        div()
                            .id("caption-max")
                            .w(px(CAPTION_W))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover))
                            .window_control_area(WindowControlArea::Max)
                            .child(if is_maximized { "❐" } else { "▢" }),
                    )
                    .child(
                        div()
                            .id("caption-close")
                            .w(px(CAPTION_W))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .hover(|d| {
                                d.bg(th.danger)
                                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            })
                            .window_control_area(WindowControlArea::Close)
                            .child("✕"),
                    ),
            )
            .when(self.screenshot_active, |root| {
                root.child(screenshot_overlay_el.unwrap_or_else(|| div().into_any_element()))
            })
            .when(self.media_viewer.is_some(), |root| {
                root.child(media_viewer_el.unwrap_or_else(|| div().into_any_element()))
            })
            .when(is_mobile && self.show_mobile_switcher, |root| {
                root.child(mobile_switcher_el.unwrap_or_else(|| div().into_any_element()))
            })
            .when(is_mobile && self.show_mobile_settings, |root| {
                root.child(mobile_settings_el.unwrap_or_else(|| div().into_any_element()))
            })
    }
}
