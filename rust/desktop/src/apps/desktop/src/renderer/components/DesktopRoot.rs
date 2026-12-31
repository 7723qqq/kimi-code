//! Desktop root render (apps/desktop/src/renderer/components/DesktopRoot.rs).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use super::RenderPrepared::{ChatPrepared, MainPrepared};

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_sync_window(window, cx);
        crate::packages::app_ui::src::theme::set_active_theme_scheme(&self.theme_scheme);
        let th = theme_for_scheme(&self.theme_scheme);
        if !self.onboarded && !self.backend.is_empty() {
            let modal = self.native_pr_preview_modal_el(th, window, cx);
            return self.onboarding_page(th, cx).when_some(modal, |root, modal| root.child(modal));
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
            panel_activity_el, panel_files_el, bottom_terminal_el, right_terminal_el, panel_browser_el, panel_changes_el,
            panel_sidechat_el, panel_context_el, panel_settings_el, panel_file_el,
            panel_turndiff_el, panel_compaction_el, panel_agent_el, media_viewer_el,
            screenshot_overlay_el, mobile_topbar_el, mobile_switcher_el, mobile_settings_el,
        } = main;
        let discard_confirm_el = if self.browser_annotation_discard_pending.is_some() {
            self.browser_annotation_discard_confirm_el(th, cx)
        } else {
            None
        };
        let announcement_el = self.announcement_dialog_el(th, cx);
        let goal_optimize_el = self.goal_optimize_overlay_el(th, cx);
        let link_card_el = self.link_card_host_el(th, window, cx);
        let pr_preview_modal = self.native_pr_preview_modal_el(th, window, cx);
        let runtime_environment_modal = self.native_runtime_environment_modal_el(window, cx);
        let global_feedback_modal = self.native_global_feedback_modal_el(window, cx);
        let feedback_login_modal = self.native_feedback_login_el(window, cx);
        let quota_reset_modal = self.native_quota_reset_modal_el(cx);
        let base_root = div()
            .track_focus(&self.root_focus)
            .id("desktop-root")
            .capture_any_mouse_down(cx.listener(|_, _, _, cx| {
                crate::apps::desktop::src::renderer::lib::sideChatFocus::native_side_chat_user_action(cx.entity_id(), false);
            }))
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                crate::apps::desktop::src::renderer::lib::sideChatFocus::native_side_chat_user_action(cx.entity_id(), event.is_held);
            }))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _window, cx| {
                for p in paths.paths() {
                    this.enqueue_attachment_upload(p.to_string_lossy().to_string());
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
                                        .border_r(px(1.))
                                        .border_color(th.line)
                                        .child(
                                            div()
                                                .px(px(11.))
                                                .pt(px(10.))
                                                .pb(px(6.))
                                                .flex_none()
                                                .flex()
                                                .flex_col()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .id("new-session")
                                                        .w_full()
                                                        .h(px(38.))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(9.))
                                                        .px(px(10.))
                                                        .rounded(px(8.))
                                                        .bg(th.bg)
                                                        .border(px(1.))
                                                        .border_color(th.line)
                                                        .shadow(vec![BoxShadow {
                                                            color: hsla(0.0, 0.0, 0.0, 0.04),
                                                            offset: point(px(0.0), px(1.0)),
                                                            blur_radius: px(3.0),
                                                            spread_radius: px(0.0),
                                                            inset: false,
                                                        }])
                                                        .hover(|d| d.bg(th.hover).border_color(th.line_strong))
                                                        .cursor_pointer()
                                                        .group("sidebar-new-group")
                                                        .child(svg().path("kimi/add-conversation.svg").size(px(15.)).text_color(th.accent))
                                                        .child(
                                                            div()
                                                                .text_size(px(14.))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(th.text)
                                                                .child(t(self.locale(), "hdr.new_session")),
                                                        )
                                                        .child(
                                                            div()
                                                                .ml_auto()
                                                                .h(px(20.))
                                                                .min_w(px(20.))
                                                                .px(px(5.))
                                                                .border(px(1.))
                                                                .border_color(th.line)
                                                                .rounded(px(5.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(11.))
                                                                        .line_height(px(16.))
                                                                        .text_color(th.muted)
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
                                                        .h(px(36.))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(8.))
                                                        .px(px(9.))
                                                        .rounded(px(9.))
                                                        .border(px(1.))
                                                        .border_color(hsla(0.0, 0.0, 0.0, 0.0))
                                                        .hover(|d| d.bg(th.hover))
                                                        .cursor_pointer()
                                                        .group("sidebar-search-group")
                                                        .child(svg().path("kimi/search.svg").size(px(14.)).text_color(th.muted))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.))
                                                                .font_weight(FontWeight::NORMAL)
                                                                .text_color(th.muted)
                                                                .child(t(self.locale(), "hdr.search")),
                                                        )
                                                        .child(
                                                            div()
                                                                .ml_auto()
                                                                .h(px(20.))
                                                                .min_w(px(20.))
                                                                .px(px(5.))
                                                                .border(px(1.))
                                                                .border_color(th.line)
                                                                .rounded(px(5.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(11.))
                                                                        .line_height(px(16.))
                                                                        .text_color(th.muted)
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
                                                    .px(px(11.))
                                                    .pt(px(2.))
                                                    .pb(px(6.))
                                                    .flex_none()
                                                    .child(
                                                        div()
                                                            .p(px(3.))
                                                            .flex()
                                                            .flex_row()
                                                            .gap(px(3.))
                                                            .rounded(px(10.))
                                                            .bg(th.hover)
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
                                                                .mx(px(4.))
                                                                .h(px(32.))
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
                                                                .rounded(px(12.))
                                                                .bg(th.bg)
                                                                .border(px(1.))
                                                                .border_color(th.line)
                                                                .shadow(vec![BoxShadow {
                                                                    color: Rgba {
                                                                        r: 21.0 / 255.0,
                                                                        g: 41.0 / 255.0,
                                                                        b: 73.0 / 255.0,
                                                                        a: 0.14,
                                                                    }
                                                                    .into(),
                                                                    offset: point(
                                                                        px(0.0),
                                                                        px(12.0),
                                                                    ),
                                                                    blur_radius: px(32.0),
                                                                    spread_radius: px(0.0),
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
                                                .border_t(px(1.))
                                                .border_color(th.line)
                                                .px(px(11.))
                                                .py(px(8.))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(4.))
                                                        .child(
                                                            div()
                                                                .id("user-menu-trigger")
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(8.))
                                                                .px(px(6.))
                                                                .py(px(5.))
                                                                .rounded(px(8.))
                                                                .hover(|d| d.bg(th.hover))
                                                                .when(self.show_user_menu, |d| d.bg(th.hover))
                                                                .cursor_pointer()
                                                                .child(
                                                                    div()
                                                                        .w(px(28.))
                                                                        .h(px(28.))
                                                                        .rounded_full()
                                                                        .bg(th.accent_soft)
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(13.))
                                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                                .text_color(th.accent)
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
                                                                        .items_center()
                                                                        .gap(px(6.))
                                                                        .child(
                                                                            div()
                                                                                .truncate()
                                                                                .text_size(px(13.))
                                                                                .font_weight(FontWeight::MEDIUM)
                                                                                .text_color(th.text)
                                                                                .child(username.clone()),
                                                                        )
                                                                        .when(
                                                                            signed_in_ui
                                                                                && !self.auth_level_name.is_empty(),
                                                                            |row| {
                                                                                row.child(
                                                                                    div()
                                                                                        .flex_none()
                                                                                        .px(px(6.))
                                                                                        .py(px(1.))
                                                                                        .rounded(px(6.))
                                                                                        .bg(th.accent_soft)
                                                                                        .text_size(px(11.))
                                                                                        .font_weight(FontWeight::MEDIUM)
                                                                                        .text_color(th.accent)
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
                                                                .child(svg().path("kimi/setting.svg").size(px(14.)).text_color(th.muted))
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
                                                        .rounded(px(12.))
                                                        .bg(th.bg)
                                                        .border(px(1.))
                                                        .border_color(th.line)
                                                        .shadow(vec![BoxShadow {
                                                            color: Rgba { r: 21.0 / 255.0, g: 41.0 / 255.0, b: 73.0 / 255.0, a: 0.14 }.into(),
                                                            offset: point(px(0.0), px(12.0)),
                                                            blur_radius: px(32.0),
                                                            spread_radius: px(0.0),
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
                                                    pop = pop.child(
                                                        crate::apps::desktop::src::renderer::components::UserMenuWorkspaceItem::user_menu_workspace_item_el(
                                                            &path_basename(&workspace_root()),
                                                            "local",
                                                            &crate::apps::desktop::src::renderer::components::UserMenuWorkspaceItem::Props {
                                                                workspace: Value::String(workspace_root()),
                                                                avatarSrc: None,
                                                                initial: "K".to_string(),
                                                                subtitle: workspace_root(),
                                                                tooltip: String::new(),
                                                                disabled: false,
                                                                switching: false,
                                                                role: "menuitem".to_string(),
                                                            },
                                                            true,
                                                        ),
                                                    );
                                                    let managed_ws_items: Vec<crate::apps::desktop::src::renderer::components::UserMenu::ManagedWorkspaceItem> =
                                                        self.settings_data
                                                            .get("workspaces")
                                                            .and_then(|d| d.get("items"))
                                                            .and_then(Value::as_array)
                                                            .map(|arr| {
                                                                arr.iter()
                                                                    .map(|w| {
                                                                        let key = w.get("id").or_else(|| w.get("root")).and_then(Value::as_str).unwrap_or("").to_string();
                                                                        let name = w.get("name").or_else(|| w.get("root")).and_then(Value::as_str).unwrap_or("").to_string();
                                                                        let root_p = w.get("root").and_then(Value::as_str).unwrap_or("");
                                                                        crate::apps::desktop::src::renderer::components::UserMenu::ManagedWorkspaceItem {
                                                                            key,
                                                                            kind: crate::apps::desktop::src::renderer::components::UserMenu::ManagedWorkspaceKind::Personal,
                                                                            business_id: None,
                                                                            name,
                                                                            current: !root_p.is_empty() && normalize_ws_key(root_p) == normalize_ws_key(&workspace_root()),
                                                                            disabled: false,
                                                                        }
                                                                    })
                                                                    .collect()
                                                            })
                                                            .unwrap_or_default();
                                                    let membership_label = if !self.auth_level_name.is_empty() {
                                                        self.auth_level_name.as_str()
                                                    } else if self.auth_is_free {
                                                        "Free"
                                                    } else {
                                                        "Pro"
                                                    };
                                                    if signed_in_ui {
                                                        let usage_summary = t(self.locale(), "settings.planUsage.title").to_string();
                                                        pop = pop.child(
                                                            div()
                                                                .id("user-menu-usage-row")
                                                                .mx(px(6.))
                                                                .my(px(4.))
                                                                .px(px(10.))
                                                                .py(px(7.))
                                                                .rounded(px(8.))
                                                                .bg(th.sidebar_bg)
                                                                .border_1()
                                                                .border_color(th.line)
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.hover))
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(2.))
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
                                                                                .child(t(self.locale(), "settings.planUsage.title")),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .px(px(6.))
                                                                                .py(px(1.))
                                                                                .rounded(px(5.))
                                                                                .bg(th.accent_soft)
                                                                                .text_size(px(10.))
                                                                                .text_color(th.accent)
                                                                                .child(membership_label.to_string()),
                                                                        ),
                                                                )
                                                                .when(!usage_summary.is_empty(), |d| {
                                                                    d.child(
                                                                        div()
                                                                            .text_size(px(11.))
                                                                            .text_color(th.muted)
                                                                            .child(usage_summary),
                                                                    )
                                                                })
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.user_menu_submenu = !this.user_menu_submenu;
                                                                        if this.user_menu_submenu {
                                                                            this.load_user_menu_usage(cx);
                                                                        }
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        );
                                                        if self.user_menu_submenu {
                                                            let account_obj = self.settings_data.get("account");
                                                            let email = account_obj
                                                                .and_then(|v| v.get("email").or_else(|| v.get("nickname")))
                                                                .and_then(Value::as_str)
                                                                .unwrap_or(&username)
                                                                .to_string();
                                                            let usage_content = self.user_menu_usage_content_el(th, cx);
                                                            pop = pop.child(
                                                                div()
                                                                    .id("account-submenu")
                                                                    .absolute()
                                                                    .left(px(236.))
                                                                    .bottom(px(0.))
                                                                    .w(px(280.))
                                                                    .p(px(10.))
                                                                    .rounded(px(12.))
                                                                    .border_1()
                                                                    .border_color(th.line)
                                                                    .bg(th.bg)
                                                                    .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
                                                                    .flex()
                                                                    .flex_col()
                                                                    .gap(px(6.))
                                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                                    .child(
                                                                        div()
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_between()
                                                                            .child(
                                                                                div()
                                                                                    .text_size(px(12.))
                                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                                    .text_color(th.text_strong)
                                                                                    .truncate()
                                                                                    .child(email),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .px(px(6.))
                                                                                    .py(px(1.))
                                                                                    .rounded(px(5.))
                                                                                    .bg(th.accent_soft)
                                                                                    .text_size(px(10.))
                                                                                    .text_color(th.accent)
                                                                                    .child(membership_label.to_string()),
                                                                            ),
                                                                    )
                                                                    .child(usage_content)
                                                                    .child(
                                                                        div()
                                                                            .id("account-submenu-open-settings")
                                                                            .px(px(8.))
                                                                            .py(px(5.))
                                                                            .rounded(px(7.))
                                                                            .border_1()
                                                                            .border_color(th.line)
                                                                            .bg(th.sidebar_bg)
                                                                            .hover(|d| d.bg(th.hover))
                                                                            .cursor_pointer()
                                                                            .text_size(px(12.))
                                                                            .text_color(th.accent)
                                                                            .child(t(self.locale(), "tab.account"))
                                                                            .on_mouse_down(
                                                                                MouseButton::Left,
                                                                                cx.listener(|this, _ev, _w, cx| {
                                                                                    cx.stop_propagation();
                                                                                    this.user_menu_submenu = false;
                                                                                    this.show_user_menu = false;
                                                                                    this.open_settings_section("account", cx);
                                                                                }),
                                                                            ),
                                                                    ),
                                                            );
                                                        }
                                                    }
                                                    let _ = &managed_ws_items;
                                                    if signed_in_ui && self.auth_is_free {
                                                        pop = pop.child(
                                                            div()
                                                                .id("user-menu-upgrade")
                                                                .mx(px(4.))
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .rounded(px(8.))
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
                                                            div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(th.line),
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
                                                                .mx(px(4.))
                                                                .h(px(28.))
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
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .when(active, |d| {
                                                                            d.child(svg().path("kimi/check.svg").size(px(12.)).text_color(th.accent))
                                                                        }),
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
                                                                .mx(px(4.))
                                                                .h(px(28.))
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
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .when(active, |d| {
                                                                            d.child(svg().path("kimi/check.svg").size(px(12.)).text_color(th.accent))
                                                                        }),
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
                                                            .mx(px(4.))
                                                            .h(px(28.))
                                                            .px(px(12.))
                                                            .rounded(px(8.))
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
                                                    pop = pop.child(div().id("user-menu-feedback").mx(px(4.)).h(px(28.)).px(px(12.)).rounded(px(8.)).flex().items_center().cursor_pointer().hover(|d| d.bg(th.hover))
                                                        .text_size(px(13.)).text_color(th.text).child(t(self.locale(), "feedback.send"))
                                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { cx.stop_propagation(); this.open_native_global_feedback("user_menu", cx); })));
                                                    if signed_in_ui {
                                                        pop = pop.child(
                                                            div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(th.line),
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
                                                                .mx(px(4.))
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .rounded(px(8.))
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
                                                            div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(th.line),
                                                        );
                                                        pop = pop.child(
                                                            div()
                                                                .id("user-menu-login")
                                                                .mx(px(4.))
                                                                .h(px(28.))
                                                                .px(px(12.))
                                                                .rounded(px(8.))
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
                                                .gap(px(12.))
                                                .px(px(20.))
                                                .when(!self.panel_open, |d| d.pr(px(48.)))
                                                .border_b(px(1.))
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
                                                                    .border(px(1.))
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
                                                                            .child(svg().path("kimi/check.svg").size(px(13.)).text_color(th.muted))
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
                                                        .child(svg().path("kimi/more.svg").size(px(14.)).text_color(th.muted))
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
                                                                    .h(px(28.))
                                                                    .px(px(10.))
                                                                    .rounded(px(8.))
                                                                    .border(px(1.))
                                                                    .border_color(th.line)
                                                                    .bg(th.bg)
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .flex_none()
                                                                    .text_size(px(12.))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(th.text)
                                                                    .hover(|d| d.bg(th.hover).border_color(th.line_strong))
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
                                                                .child(svg().path("kimi/refresh.svg").size(px(13.)).text_color(th.muted))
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
                                                                .w(px(30.))
                                                                .h(px(30.))
                                                                .rounded(px(8.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(14.))
                                                                .text_color(if self.show_session_info { th.accent } else { th.muted })
                                                                .when(self.show_session_info, |d| d.bg(th.accent_soft))
                                                                .hover(|d| d.bg(th.hover).text_color(th.text))
                                                                .cursor_pointer()
                                                                .child(svg().path("kimi/info.svg").size(px(14.)).text_color(if self.show_session_info { th.accent } else { th.muted }))
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.show_session_info =
                                                                            !this.show_session_info;
                                                                        this.show_session_menu = false;
                                                                        this.show_openin_menu = false;
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("terminal-btn")
                                                                .w(px(30.))
                                                                .h(px(30.))
                                                                .rounded(px(8.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .flex_none()
                                                                .text_size(px(12.))
                                                                .text_color(if self.panel_open && self.panel_page == PanelPage::Terminal { th.accent } else { th.muted })
                                                                .hover(|d| d.bg(th.hover).text_color(th.text))
                                                                .cursor_pointer()
                                                                .child(svg().path("kimi/terminal.svg").size(px(14.)).text_color(if self.panel_open && self.panel_page == PanelPage::Terminal { th.accent } else { th.muted }))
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
                                    .when(
                                        crate::apps::desktop::src::renderer::components::chat::ViewToggles::should_show_panel_button(true, self.panel_open)
                                            || self.panel_open,
                                        |col| {
                                            col.child(
                                                div()
                                                    .id("panel-toggle")
                                                    .absolute()
                                                    .top(px(11.))
                                                    .right(px(12.))
                                                    .w(px(30.))
                                                    .h(px(30.))
                                                    .rounded(px(8.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(13.))
                                                    .text_color(if self.panel_open { th.accent } else { th.muted })
                                                    .when(self.panel_open, |d| d.bg(th.accent_soft))
                                                    .hover(|d| d.bg(th.hover).text_color(th.text))
                                                    .cursor_pointer()
                                                    .child(svg().path(if self.panel_open { "kimi/right-panel.svg" } else { "kimi/right-panel-expand.svg" }).size(px(14.)).text_color(if self.panel_open { th.accent } else { th.muted }))
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|this, _ev, _w, cx| {
                                                            this.panel_open = !this.panel_open;
                                                            cx.notify();
                                                        }),
                                                    ),
                                            )
                                        },
                                    )
                                    .when(self.show_session_info, |col| {
                                        let row_opt = self
                                            .selected
                                            .as_ref()
                                            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
                                            .cloned();
                                        let sid_str = self.selected.clone().unwrap_or_default();
                                        let model_str = row_opt
                                            .as_ref()
                                            .map(|r| r.model.clone())
                                            .filter(|m| !m.is_empty())
                                            .unwrap_or_else(|| "默认模型".to_string());
                                        let branch_str = row_opt
                                            .as_ref()
                                            .map(|r| r.git_branch.clone())
                                            .filter(|b| !b.is_empty())
                                            .unwrap_or_else(|| "未检出".to_string());
                                        let perm_str = match self.perm_mode.as_str() {
                                            "yolo" => "自动允许",
                                            "auto" => "完全自动",
                                            _ => "必要时询问",
                                        };
                                        let ctx_str = if self.ctx_max > 0 {
                                            format!(
                                                "{} / {}",
                                                formatTokens::formatTokens(self.ctx_tokens as i64),
                                                formatTokens::formatTokens(self.ctx_max as i64)
                                            )
                                        } else {
                                            "—".to_string()
                                        };
                                        let si_row = |k: &'static str, v: String, th: Theme| {
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(10.))
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .text_size(px(12.))
                                                        .text_color(th.muted)
                                                        .child(k),
                                                )
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .truncate()
                                                        .text_size(px(12.))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(th.text)
                                                        .child(v),
                                                )
                                        };
                                        let sid_copy = sid_str.clone();
                                        col.child(
                                            div()
                                                .id("session-info-panel")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|_this, _ev, _w, cx| {
                                                        cx.stop_propagation();
                                                    }),
                                                )
                                                .absolute()
                                                .top(px(PANEL_HEAD_H + 6.0))
                                                .right(px(14.))
                                                .w(px(300.))
                                                .rounded(px(16.))
                                                .bg(th.bg)
                                                .border(px(1.))
                                                .border_color(th.line)
                                                .shadow(vec![BoxShadow {
                                                    color: Rgba {
                                                        r: 21.0 / 255.0,
                                                        g: 41.0 / 255.0,
                                                        b: 73.0 / 255.0,
                                                        a: 0.14,
                                                    }
                                                    .into(),
                                                    offset: point(px(0.0), px(18.0)),
                                                    blur_radius: px(48.0),
                                                    spread_radius: px(0.0),
                                                    inset: false,
                                                }])
                                                .p(px(12.))
                                                .flex()
                                                .flex_col()
                                                .gap(px(10.))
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
                                                                .child("会话信息"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("session-info-close")
                                                                .w(px(24.))
                                                                .h(px(24.))
                                                                .rounded(px(6.))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .cursor_pointer()
                                                                .text_size(px(12.))
                                                                .text_color(th.muted)
                                                                .hover(|d| d.bg(th.hover).text_color(th.text))
                                                                .child("×")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.show_session_info = false;
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(10.))
                                                        .rounded(px(12.))
                                                        .bg(th.sidebar_bg)
                                                        .border(px(1.))
                                                        .border_color(th.line)
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(6.))
                                                        .child(si_row("模型", model_str, th))
                                                        .child(si_row("权限", perm_str.to_string(), th))
                                                        .child(si_row("上下文", ctx_str, th))
                                                        .when(!sid_str.is_empty(), |c| {
                                                            c.child(si_row("会话 ID", sid_str, th))
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(10.))
                                                        .rounded(px(12.))
                                                        .bg(th.sidebar_bg)
                                                        .border(px(1.))
                                                        .border_color(th.line)
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(6.))
                                                        .child(si_row(
                                                            "工作区",
                                                            if selected_ws.is_empty() {
                                                                "—".to_string()
                                                            } else {
                                                                selected_ws.clone()
                                                            },
                                                            th,
                                                        ))
                                                        .child(si_row("分支", branch_str, th))
                                                        .when_some(row_opt.as_ref(), |c, r| {
                                                            if r.git_additions > 0 || r.git_deletions > 0 {
                                                                c.child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_between()
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(12.))
                                                                                .text_color(th.muted)
                                                                                .child("改动"),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex()
                                                                                .items_center()
                                                                                .gap(px(6.))
                                                                                .text_size(px(12.))
                                                                                .font_weight(FontWeight::MEDIUM)
                                                                                .child(
                                                                                    div()
                                                                                        .text_color(th.success)
                                                                                        .child(format!("+{}", r.git_additions)),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .text_color(th.danger)
                                                                                        .child(format!("−{}", r.git_deletions)),
                                                                                ),
                                                                        ),
                                                                )
                                                            } else {
                                                                c
                                                            }
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .gap(px(6.))
                                                        .child(
                                                            div()
                                                                .id("si-open-changes")
                                                                .px(px(9.))
                                                                .py(px(5.))
                                                                .rounded(px(8.))
                                                                .bg(th.bg)
                                                                .border(px(1.))
                                                                .border_color(th.line)
                                                                .cursor_pointer()
                                                                .text_size(px(12.))
                                                                .text_color(th.text)
                                                                .hover(|d| d.bg(th.accent_soft).border_color(th.accent).text_color(th.accent))
                                                                .child("查看改动")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.show_session_info = false;
                                                                        this.open_panel_page(PanelPage::Changes, cx);
                                                                    }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("si-open-context")
                                                                .px(px(9.))
                                                                .py(px(5.))
                                                                .rounded(px(8.))
                                                                .bg(th.bg)
                                                                .border(px(1.))
                                                                .border_color(th.line)
                                                                .cursor_pointer()
                                                                .text_size(px(12.))
                                                                .text_color(th.text)
                                                                .hover(|d| d.bg(th.accent_soft).border_color(th.accent).text_color(th.accent))
                                                                .child("上下文")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|this, _ev, _w, cx| {
                                                                        this.show_session_info = false;
                                                                        this.open_context_panel(cx);
                                                                    }),
                                                                ),
                                                        )
                                                        .when(!sid_copy.is_empty(), |acts| {
                                                            acts.child(
                                                                div()
                                                                    .id("si-copy-id")
                                                                    .px(px(9.))
                                                                    .py(px(5.))
                                                                    .rounded(px(8.))
                                                                    .bg(th.bg)
                                                                    .border(px(1.))
                                                                    .border_color(th.line)
                                                                    .cursor_pointer()
                                                                    .text_size(px(12.))
                                                                    .text_color(th.text)
                                                                    .hover(|d| d.bg(th.accent_soft).border_color(th.accent).text_color(th.accent))
                                                                    .child("复制 ID")
                                                                    .on_mouse_down(
                                                                        MouseButton::Left,
                                                                        cx.listener(move |this, _ev, _w, cx| {
                                                                            cx.write_to_clipboard(ClipboardItem::new_string(sid_copy.clone()));
                                                                            this.status = "已复制会话 ID".into();
                                                                            this.show_session_info = false;
                                                                            cx.notify();
                                                                        }),
                                                                    ),
                                                            )
                                                        }),
                                                ),
                                        )
                                    })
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
                                        .border_l(px(1.))
                                        .border_color(th.line)
                                        .child(
                                            div()
                                                .relative()
                                                .h(px(PANEL_HEAD_H))
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .pl(px(12.))
                                                .pr(px(16.))
                                                .border_b(px(1.))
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
                                                                    .child({
                                                                        let preview_glyph = match self.panel_page {
                                                                            PanelPage::Activity => "kimi/histogram.svg",
                                                                            PanelPage::Changes => "kimi/git-branch-cloud.svg",
                                                                            PanelPage::Browser => "kimi/browser.svg",
                                                                            PanelPage::Terminal => "kimi/terminal.svg",
                                                                            PanelPage::Files | PanelPage::File => "kimi/folder.svg",
                                                                            PanelPage::SideChat => "kimi/side-chat.svg",
                                                                            PanelPage::Context => "kimi/info.svg",
                                                                            PanelPage::Settings => "kimi/setting.svg",
                                                                            _ => "kimi/file.svg",
                                                                        };
                                                                        crate::packages::app_components::src::panel::PanelTabLabel::panel_tab_label_el(
                                                                            &self.panel_tab_title(),
                                                                            preview_glyph,
                                                                            None,
                                                                            th,
                                                                        )
                                                                        .text_size(px(13.))
                                                                        .text_color(th.text)
                                                                    })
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
                                                                            .child(svg().path("kimi/close.svg").size(px(11.)).text_color(th.muted))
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
                                                                            .h(px(PANEL_HEAD_H))
                                                                            .max_w(px(168.))
                                                                            .flex_none()
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap(px(5.))
                                                                            .px(px(10.))
                                                                            .border_b(px(2.))
                                                                            .border_color(if is_active {
                                                                                th.accent
                                                                            } else {
                                                                                hsla(0.0, 0.0, 0.0, 0.0)
                                                                            })
                                                                            .when(is_active, |d| d.bg(th.selected_soft))
                                                                            .hover(|d| d.bg(th.hover))
                                                                            .cursor_pointer()
                                                                            .child({
                                                                                let tab_glyph = match tab.page {
                                                                                    PanelPage::Changes => "kimi/git-branch-cloud.svg",
                                                                                    PanelPage::Browser => "kimi/browser.svg",
                                                                                    PanelPage::Terminal => "kimi/terminal.svg",
                                                                                    PanelPage::Files | PanelPage::File => "kimi/folder.svg",
                                                                                    PanelPage::SideChat => "kimi/side-chat.svg",
                                                                                    PanelPage::Context => "kimi/info.svg",
                                                                                    PanelPage::Settings => "kimi/setting.svg",
                                                                                    _ => "kimi/file.svg",
                                                                                };
                                                                                crate::packages::app_components::src::panel::PanelTabLabel::panel_tab_label_el(
                                                                                    &title,
                                                                                    tab_glyph,
                                                                                    None,
                                                                                    th,
                                                                                )
                                                                                .text_size(px(13.))
                                                                                .font_weight(if is_active {
                                                                                    FontWeight::SEMIBOLD
                                                                                } else {
                                                                                    FontWeight::NORMAL
                                                                                })
                                                                                .text_color(if is_active {
                                                                                    th.accent
                                                                                } else {
                                                                                    th.muted
                                                                                })
                                                                            })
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
                                                                                    .child(svg().path("kimi/close.svg").size(px(11.)).text_color(th.muted))
                                                                                    .on_mouse_down(
                                                                                        MouseButton::Left,
                                                                                        cx.listener(move |this, _ev, _w, cx| {
                                                                                            cx.stop_propagation();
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
                                                        gpui_kit::deferred(div()
                                                            .id("panel-add-menu")
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                cx.listener(|_this, _ev, _w, cx| {
                                                                    cx.stop_propagation();
                                                                }),
                                                            )
                                                            .absolute()
                                                            .top(px(PANEL_HEAD_H + 2.))
                                                            .right(px(8.))
                                                            .w(px(220.))
                                                            .rounded(px(12.))
                                                            .bg(th.bg)
                                                            .border(px(1.))
                                                            .border_color(th.line)
                                                            .shadow(vec![BoxShadow {
                                                                color: Rgba { r: 21.0 / 255.0, g: 41.0 / 255.0, b: 73.0 / 255.0, a: 0.14 }.into(),
                                                                offset: point(px(0.0), px(12.0)),
                                                                blur_radius: px(32.0),
                                                                spread_radius: px(0.0),
                                                                inset: false,
                                                            }])
                                                            .flex()
                                                            .flex_col()
                                                            .py(px(4.))
                                                            .children(
                                                                [
                                                                    (PanelPage::Activity, "kimi/histogram.svg"),
                                                                    (PanelPage::Changes, "kimi/git-branch-cloud.svg"),
                                                                    (PanelPage::Browser, "kimi/browser.svg"),
                                                                    (PanelPage::Terminal, "kimi/terminal.svg"),
                                                                    (PanelPage::Files, "kimi/folder.svg"),
                                                                    (PanelPage::SideChat, "kimi/side-chat.svg"),
                                                                    (PanelPage::Context, "kimi/info.svg"),
                                                                    (PanelPage::Settings, "kimi/setting.svg"),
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
                                                                        .mx(px(4.))
                                                                        .h(px(32.))
                                                                        .px(px(12.))
                                                                        .rounded(px(8.))
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_2()
                                                                        .cursor_pointer()
                                                                        .hover(|d| d.bg(th.hover))
                                                                        .child(
                                                                            svg()
                                                                                .path(*glyph)
                                                                                .size(px(14.))
                                                                                .flex_none()
                                                                                .text_color(th.muted),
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
                                                            )),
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
                                                    let ctx_models: Vec<crate::packages::app_components::src::panel::PanelContextMenu::PanelContextMenuItem> = items
                                                        .iter()
                                                        .map(|(lbl, dis, act)| crate::packages::app_components::src::panel::PanelContextMenu::PanelContextMenuItem {
                                                            id: format!("ctx-{act}"),
                                                            label: (*lbl).to_string(),
                                                            icon: None,
                                                            disabled: *dis,
                                                        })
                                                        .collect();
                                                    d.child(
                                                        gpui_kit::deferred(div()
                                                            .id("panel-tab-ctx-menu")
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                cx.listener(|_this, _ev, _w, cx| {
                                                                    cx.stop_propagation();
                                                                }),
                                                            )
                                                            .absolute()
                                                            .top(px(PANEL_HEAD_H + 2.))
                                                            .left(px(8.))
                                                            .w(px(200.))
                                                            .rounded(px(12.))
                                                            .bg(th.bg)
                                                            .border(px(1.))
                                                            .border_color(th.line)
                                                            .shadow(vec![BoxShadow {
                                                                color: Rgba { r: 21.0 / 255.0, g: 41.0 / 255.0, b: 73.0 / 255.0, a: 0.14 }.into(),
                                                                offset: point(px(0.0), px(12.0)),
                                                                blur_radius: px(32.0),
                                                                spread_radius: px(0.0),
                                                                inset: false,
                                                            }])
                                                            .flex()
                                                            .flex_col()
                                                            .py(px(4.))
                                                            .children(
                                                                ctx_models
                                                                    .iter()
                                                                    .enumerate()
                                                                    .map(|(item_ix, item)| {
                                                                        let label = item.label.clone();
                                                                        let disabled = item.disabled;
                                                                        let action = items[item_ix].2;
                                                                        div()
                                                                            .id(("panel-tab-ctx-item", item_ix))
                                                                            .mx(px(4.))
                                                                            .h(px(32.))
                                                                            .px(px(12.))
                                                                            .rounded(px(8.))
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
                                                            )),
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
                                                        .w(px(300.))
                                                        .max_w(relative(0.92))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(8.));
                                                    let launcher_h = if crate::apps::desktop::src::renderer::components::panel::PanelLauncher::item_size(is_mobile) == "lg" {
                                                        54.
                                                    } else {
                                                        48.
                                                    };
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
                                                                .h(px(launcher_h))
                                                                .px(px(10.))
                                                                .rounded(px(11.))
                                                                .border(px(1.))
                                                                .border_color(th.line)
                                                                .bg(th.bg)
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(11.))
                                                                .cursor_pointer()
                                                                .hover(|d| d.bg(th.accent_soft).border_color(th.accent))
                                                                .child(
                                                                    div()
                                                                        .w(px(32.))
                                                                        .h(px(32.))
                                                                        .rounded(px(9.))
                                                                        .bg(th.accent_soft)
                                                                        .flex_none()
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .text_size(px(14.))
                                                                        .text_color(th.accent)
                                                                        .child(glyph),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(14.))
                                                                        .font_weight(FontWeight::MEDIUM)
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
                                                .when(self.panel_page == PanelPage::Activity, |body| {
                                                    body.child(
                                                        panel_activity_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Files, |body| {
                                                    body.child(
                                                        panel_files_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
                                                })
                                                .when(self.panel_page == PanelPage::Terminal, |body| {
                                                    body.child(
                                                        right_terminal_el
                                                            .unwrap_or_else(|| div().into_any_element()),
                                                    )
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
                        .top(px(TITLEBAR_H))
                        .bottom_0()
                        .left(px(side_w - 4.))
                        .w(px(8.))
                        .cursor_col_resize()
                        .group("sidebar-resize-handle-group")
                        .child(
                            crate::packages::app_components::src::ResizeHandle::resize_handle_el(
                                self.dragging_sidebar,
                                th,
                            )
                            .w(px(2.))
                            .mx_auto()
                            .bg(if self.dragging_sidebar {
                                th.accent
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
                        .top(px(TITLEBAR_H))
                        .bottom_0()
                        .left(px(vw - panel_w - 4.))
                        .w(px(8.))
                        .cursor_col_resize()
                        .group("panel-resize-handle-group")
                        .child(
                            div()
                                .w(px(2.))
                                .h_full()
                                .mx_auto()
                                .bg(if self.dragging_panel {
                                    th.accent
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
                    .h(px(TITLEBAR_H))
                    .flex()
                    .flex_row()
                    .items_center()
                    .bg(th.bg)
                    .border_b(px(1.))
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
                    .when(cfg!(debug_assertions), |d| {
                        let build_info = crate::apps::desktop::src::renderer::components::DebugMenu::DebugBuildInfo {
                            version: env!("CARGO_PKG_VERSION").to_string(),
                            sha: String::new(),
                            short: String::new(),
                            built: String::new(),
                        };
                        d.child(
                            crate::apps::desktop::src::renderer::components::DebugMenu::debug_menu_el(
                                "DEV",
                                "",
                                false,
                                false,
                                &build_info,
                                None,
                            ),
                        )
                    })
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
            });
        let discard_child: AnyElement =
            discard_confirm_el.unwrap_or_else(|| div().into_any_element());
        let confirm_host = crate::packages::app_components::src::dialogs::ConfirmDialogHost::confirm_dialog_host_el(
            Some(discard_child),
            th,
        );
        let confirm_preview = self.browser_annotation_discard_pending.as_ref().map(|_pending| {
            let confirm_el = crate::packages::app_components::src::dialogs::ConfirmDialog::confirm_dialog_el(
                &crate::packages::app_components::src::dialogs::ConfirmDialog::ConfirmDialogProps {
                    open: true,
                    title: t(self.locale(), "browserReference.discardDraftTitle").to_string(),
                    message: None,
                    blocks: None,
                    rows: None,
                    confirm_label: None,
                    cancel_label: None,
                    variant: "danger".to_string(),
                    loading: false,
                    hide_cancel: false,
                    initial_focus: "cancel".to_string(),
                    checkbox_label: None,
                    checked: false,
                    size: None,
                    panel_class: None,
                },
                th,
                Vec::new(),
            )
            .into_any_element();
            let host_el = crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayConfirmHost::browser_overlay_confirm_host_el(
                &crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayConfirmHost::ConfirmHostRequest {
                    seq: 0,
                    title: t(self.locale(), "browserReference.discardDraftTitle").to_string(),
                    message: String::new(),
                    confirm_label: None,
                    cancel_label: None,
                    variant: Some("danger".to_string()),
                    loading: false,
                    checkbox: None,
                },
                true,
                self.locale(),
            );
            let overlay_host_confirm = crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayHostConfirm::browser_overlay_host_confirm_el(
                &crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayHostConfirm::BrowserOverlayHostConfirmLabels {
                    title: t(self.locale(), "browserReference.discardDraftTitle").to_string(),
                    message: String::new(),
                    confirm_label: t(self.locale(), "common.confirm").to_string(),
                    cancel_label: t(self.locale(), "common.cancel").to_string(),
                },
                true,
            );
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(confirm_el)
                .child(host_el)
                .child(overlay_host_confirm)
                .into_any_element()
        });
        let annotation_overlay = self.browser_annotation_pending.as_ref().map(|pending| {
            let notice_el = crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayNotice::browser_overlay_notice_el(
                th,
                &crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayNotice::BrowserOverlayNoticeState {
                    open: true,
                    message: t(self.locale(), "browserReference.pickHint").replace("{modifier}", if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }),
                    link_label: String::new(),
                    hide_scheduled: false,
                    placement: None,
                },
                cx,
            );
            let details_val = json!({
                "captureId": pending.capture_id,
                "existingRef": pending.existing_ref,
                "readOnly": pending.read_only,
            });
            let details_el = crate::apps::desktop::src::renderer::components::browser_overlay::AnnotationDetails::annotation_details_el(
                th,
                &details_val,
                pending.read_only,
                cx,
            );
            let section_el = crate::apps::desktop::src::renderer::components::browser_overlay::AnnotationSection::annotation_section_content_el(
                true,
                details_el,
            );
            let entry_el = crate::apps::desktop::src::renderer::components::browser_overlay::BrowserOverlayMenuEntry::browser_overlay_menu_entry_el(
                th,
                &crate::apps::desktop::src::shared::browser_overlay::BrowserOverlayEntryData::Note {
                    id: pending.capture_id.clone(),
                    label: t(self.locale(), "browserReference.pickHint").replace("{modifier}", if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" }),
                },
                false,
                0,
                0,
                cx,
            );
            div().flex().flex_col().gap_1().child(notice_el).child(section_el).child(entry_el).into_any_element()
        });
        let toast_el = (!self.status.is_empty()).then(|| {
            crate::packages::app_components::src::AppToasts::app_toasts_el(
                &[("info".to_string(), self.status.clone())],
                th,
            )
            .into_any_element()
        });
        let announcement_child: AnyElement =
            announcement_el.unwrap_or_else(|| div().into_any_element());
        let link_card_child: AnyElement =
            link_card_el.unwrap_or_else(|| div().into_any_element());
        let peek_el: Option<AnyElement> = self.peek_quote.clone().map(|quote| {
            let quote_for_input = quote.clone();
            let quote_for_side = quote.clone();
            let quote_for_reply = quote.clone();
            let mut card = div()
                .id("peek-popover")
                .absolute()
                .right(px(24.))
                .bottom(px(88.))
                .w(px(360.))
                .max_h(px(440.))
                .p(px(14.))
                .rounded(px(16.))
                .border_1()
                .border_color(th.line)
                .bg(th.bg)
                .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
                .flex()
                .flex_col()
                .gap(px(10.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .child(if self.locale() == Locale::Zh { "引用追问" } else { "Quote follow-up" }),
                        )
                        .child(
                            div()
                                .id("peek-close-btn")
                                .w(px(24.))
                                .h(px(24.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|d| d.bg(th.hover))
                                .child(svg().path("kimi/close.svg").size(px(13.)).text_color(th.muted))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, cx| {
                                        this.peek_quote = None;
                                        this.peek_replies.clear();
                                        cx.notify();
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("peek-quote-scroll")
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .border_l(px(2.))
                        .border_color(th.accent)
                        .bg(th.accent_soft)
                        .text_size(px(12.))
                        .text_color(th.text)
                        .max_h(px(90.))
                        .overflow_y_scroll()
                        .child(quote),
                );
            if !self.peek_replies.is_empty() {
                let mut replies_col = div()
                    .id("peek-replies-scroll")
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.));
                for (q, a) in &self.peek_replies {
                    replies_col = replies_col.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .self_end()
                                    .px(px(8.))
                                    .py(px(4.))
                                    .rounded(px(10.))
                                    .bg(th.user_bubble)
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(q.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(a.clone()),
                            ),
                    );
                }
                card = card.child(replies_col);
            }
            card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(th.line)
                    .bg(th.sidebar_bg)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Textarea::new(&self.peek_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("peek-send-btn")
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(8.))
                            .bg(th.send_bg)
                            .hover(|d| d.bg(th.send_bg_hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(th.send_icon)
                            .child(if self.locale() == Locale::Zh { "发送" } else { "Ask" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let ask = this.peek_input.read(cx).value().trim().to_string();
                                    if ask.is_empty() {
                                        return;
                                    }
                                    this.peek_replies.push((
                                        ask.clone(),
                                        if this.locale() == Locale::Zh {
                                            "已转入侧聊继续回答".to_string()
                                        } else {
                                            "Sent to side chat".to_string()
                                        },
                                    ));
                                    this.side_quote = Some(quote_for_reply.clone());
                                    this.agent_prefill_pending.push((this.peek_input.clone(), String::new()));
                                    this.agent_prefill_pending.push((this.side_input.clone(), ask));
                                    this.open_panel_page(PanelPage::SideChat, cx);
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("peek-quote-to-input")
                            .px(px(9.))
                            .py(px(4.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(th.line)
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .text_size(px(11.))
                            .text_color(th.text)
                            .child(if self.locale() == Locale::Zh { "插入输入框" } else { "Quote to input" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    let quoted = format!("> {}\n\n", quote_for_input.replace('\n', "\n> "));
                                    this.input_refill_pending = Some(quoted);
                                    this.peek_quote = None;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("peek-open-sidechat")
                            .px(px(9.))
                            .py(px(4.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(th.line)
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .text_size(px(11.))
                            .text_color(th.accent)
                            .child(if self.locale() == Locale::Zh { "打开侧聊" } else { "Side chat" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.side_quote = Some(quote_for_side.clone());
                                    this.peek_quote = None;
                                    this.open_panel_page(PanelPage::SideChat, cx);
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .into_any_element()
        });
        base_root
            .child(confirm_host)
            .when_some(confirm_preview, |r, el| r.child(el))
            .when_some(annotation_overlay, |r, el| r.child(el))
            .when_some(toast_el, |r, el| r.child(el))
            .child(gpui_kit::deferred(self.feedback_receipts_el(th, cx)))
            .child(link_card_child)
            .when_some(peek_el, |r, el| r.child(el))
            .when_some(goal_optimize_el, |r, el| r.child(el))
            .child(announcement_child)
            .when_some(pr_preview_modal, |r, el| r.child(el))
            .when_some(runtime_environment_modal, |r, el| r.child(el))
            .when_some(quota_reset_modal, |r, el| r.child(el))
            .when_some(global_feedback_modal, |r, el| r.child(el))
            .when_some(feedback_login_modal, |r, el| r.child(el))
    }
}

impl Desktop {
    pub fn goal_optimize_overlay_el(
        &mut self,
        th: Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.goal_optimize.open {
            return None;
        }
        use crate::packages::app_components::src::chat::dock::GoalOptimizeDialog::{
            goal_optimize_dialog_el, GoalOptimizePhase,
        };
        let locale = self.locale();
        let state = self.goal_optimize.clone();
        let mut other_attached = false;
        let allow_other_qids: Vec<String> = state
            .question
            .as_ref()
            .and_then(|q| q.get("questions"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|item| item.get("allowOther").and_then(Value::as_bool).unwrap_or(true))
                    .filter_map(|item| item.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let active_other_qid = self
            .goal_opt_active_other_qid
            .clone()
            .filter(|q| allow_other_qids.iter().any(|x| x == q))
            .or_else(|| allow_other_qids.first().cloned());
        let question_el: Option<AnyElement> = if state.phase == GoalOptimizePhase::Ask {
            state.question.as_ref().map(|q| {
                let mut qbox = div().flex().flex_col().gap(px(10.));
                if let Some(items) = q.get("questions").and_then(Value::as_array) {
                    for item in items.iter() {
                        let qid = item
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let header = item
                            .get("header")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let prompt = item
                            .get("question")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let multi_select = item
                            .get("multiSelect")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let allow_other = item
                            .get("allowOther")
                            .and_then(Value::as_bool)
                            .unwrap_or(true);
                        let mut card = div()
                            .p(px(10.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(th.line)
                            .bg(th.bg)
                            .flex()
                            .flex_col()
                            .gap(px(6.));
                        if !header.is_empty() {
                            card = card.child(
                                div()
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(th.accent)
                                    .child(header),
                            );
                        }
                        card = card.child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.text)
                                .child(prompt),
                        );
                        if let Some(opts) = item.get("options").and_then(Value::as_array) {
                            for opt in opts.iter() {
                                let oid = opt
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let label = opt
                                    .get("label")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let desc = opt
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                let selected = state.is_option_selected(&qid, &oid);
                                let mark = if multi_select {
                                    if selected { "[✓]" } else { "[ ]" }
                                } else if selected {
                                    "(●)"
                                } else {
                                    "( )"
                                };
                                let display_label = if desc.is_empty() {
                                    format!("{mark} {label}")
                                } else {
                                    format!("{mark} {label} — {desc}")
                                };
                                let qid_c = qid.clone();
                                let oid_c = oid.clone();
                                let btn = self.settings_btn(
                                    "goal-opt-opt",
                                    &display_label,
                                    th,
                                    cx,
                                    move |this, cx| {
                                        this.goal_optimize.toggle_option(&qid_c, &oid_c, multi_select);
                                        cx.notify();
                                    },
                                );
                                card = card.child(btn);
                            }
                        }
                        if allow_other {
                            let is_active_other = active_other_qid.as_deref() == Some(qid.as_str());
                            let saved_other = state.other_text(&qid).to_string();
                            if is_active_other && !other_attached {
                                other_attached = true;
                                card = card.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .pt(px(4.))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(th.muted)
                                                .child(t(locale, "question.otherLabel").to_string()),
                                        )
                                        .child(self.settings_input_el(&self.goal_opt_other_in, th)),
                                );
                            } else {
                                let qid_sel = qid.clone();
                                let btn_label = if saved_other.is_empty() {
                                    t(locale, "question.otherLabel").to_string()
                                } else {
                                    format!("{}: {saved_other}", t(locale, "question.otherLabel"))
                                };
                                card = card.child(self.settings_btn(
                                    "goal-opt-other-sel",
                                    &btn_label,
                                    th,
                                    cx,
                                    move |this, cx| {
                                        let existing = this.goal_optimize.other_text(&qid_sel).to_string();
                                        this.goal_opt_active_other_qid = Some(qid_sel.clone());
                                        this.agent_prefill_pending
                                            .push((this.goal_opt_other_in.clone(), existing));
                                        cx.notify();
                                    },
                                ));
                            }
                        }
                        qbox = qbox.child(card);
                    }
                }
                qbox.into_any_element()
            })
        } else {
            None
        };

        let mut footer: Vec<AnyElement> = Vec::new();
        match state.phase {
            GoalOptimizePhase::Running => {
                footer.push(
                    self.settings_btn(
                        "goal-opt-cancel",
                        t(locale, "status.goalOptimizeCancel"),
                        th,
                        cx,
                        |this, cx| {
                            this.goal_optimize.close();
                            this.agent_prefill_pending.push((this.goal_opt_other_in.clone(), String::new()));
                            cx.notify();
                        },
                    )
                    .into_any_element(),
                );
            }
            GoalOptimizePhase::Ask => {
                footer.push(
                    self.settings_btn(
                        "goal-opt-skip",
                        t(locale, "status.goalOptimizeSkip"),
                        th,
                        cx,
                        |this, cx| {
                            let obj = this.goal_optimize.original_objective.clone();
                            let crit = this.goal_optimize.original_criterion.clone();
                            let seq = this.goal_optimize.begin_request();
                            this.goal_opt_active_other_qid = None;
                            this.agent_prefill_pending.push((this.goal_opt_other_in.clone(), String::new()));
                            if let Some(id) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::OptimizeGoal(id, obj, crit, None, seq));
                            } else {
                                this.goal_optimize.apply_no_session(seq, this.locale());
                            }
                            cx.notify();
                        },
                    )
                    .into_any_element(),
                );
                if state.has_any_answer() {
                    footer.push(
                        div()
                            .id("goal-opt-submit")
                            .px(px(14.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(th.send_bg)
                            .hover(|d| d.bg(th.send_bg_hover))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.send_icon)
                            .child(t(locale, "question.submit").to_string())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    let answers = this.goal_optimize.build_answers_payload();
                                    let obj = this.goal_optimize.original_objective.clone();
                                    let crit = this.goal_optimize.original_criterion.clone();
                                    let seq = this.goal_optimize.begin_request();
                                    this.goal_opt_active_other_qid = None;
                                    this.agent_prefill_pending.push((this.goal_opt_other_in.clone(), String::new()));
                                    if let Some(id) = this.selected.clone() {
                                        let _ = this.cmd_tx.send(UiCmd::OptimizeGoal(
                                            id,
                                            obj,
                                            crit,
                                            Some(answers),
                                            seq,
                                        ));
                                    } else {
                                        this.goal_optimize.apply_no_session(seq, this.locale());
                                    }
                                    cx.notify();
                                }),
                            )
                            .into_any_element(),
                    );
                }
            }
            GoalOptimizePhase::Review => {
                footer.push(
                    self.settings_btn(
                        "goal-opt-discard",
                        t(locale, "status.goalOptimizeDiscard"),
                        th,
                        cx,
                        |this, cx| {
                            this.goal_optimize.close();
                            this.goal_opt_active_other_qid = None;
                            cx.notify();
                        },
                    )
                    .into_any_element(),
                );
                footer.push(
                    self.settings_btn(
                        "goal-opt-reask",
                        t(locale, "status.goalOptimizeReask"),
                        th,
                        cx,
                        |this, cx| {
                            let obj = this.goal_optimize.original_objective.clone();
                            let crit = this.goal_optimize.original_criterion.clone();
                            let seq = this.goal_optimize.begin_request();
                            if let Some(id) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::OptimizeGoal(id, obj, crit, None, seq));
                            } else {
                                this.goal_optimize.apply_no_session(seq, this.locale());
                            }
                            cx.notify();
                        },
                    )
                    .into_any_element(),
                );
                footer.push(
                    div()
                        .id("goal-opt-accept")
                        .px(px(14.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .bg(th.send_bg)
                        .hover(|d| d.bg(th.send_bg_hover))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.send_icon)
                        .child(t(locale, "status.goalOptimizeAccept").to_string())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                if let Some(accepted) = this.goal_optimize.take_accepted() {
                                    if let Some(id) = this.selected.clone() {
                                        let _ = this.cmd_tx.send(UiCmd::EditSessionGoal(
                                            id,
                                            accepted.objective,
                                            accepted.completion_criterion,
                                        ));
                                    } else {
                                        this.status = t(this.locale(), "status.goalOptimizeNoSession").to_string();
                                    }
                                }
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
            GoalOptimizePhase::Error => {
                footer.push(
                    self.settings_btn(
                        "goal-opt-err-discard",
                        t(locale, "status.goalOptimizeDiscard"),
                        th,
                        cx,
                        |this, cx| {
                            this.goal_optimize.close();
                            this.goal_opt_active_other_qid = None;
                            cx.notify();
                        },
                    )
                    .into_any_element(),
                );
                footer.push(
                    self.settings_btn(
                        "goal-opt-retry",
                        t(locale, "status.goalOptimizeRetry"),
                        th,
                        cx,
                        |this, cx| {
                            let obj = this.goal_optimize.original_objective.clone();
                            let crit = this.goal_optimize.original_criterion.clone();
                            let seq = this.goal_optimize.begin_request();
                            if let Some(id) = this.selected.clone() {
                                let _ = this.cmd_tx.send(UiCmd::OptimizeGoal(id, obj, crit, None, seq));
                            } else {
                                this.goal_optimize.apply_no_session(seq, this.locale());
                            }
                            cx.notify();
                        },
                    )
                    .into_any_element(),
                );
            }
        }

        let can_dismiss = state.can_dismiss_on_overlay();
        let close_button: Option<AnyElement> = can_dismiss.then(|| {
            div()
                .id("goal-opt-close")
                .w(px(28.))
                .h(px(28.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child(svg().path("kimi/close.svg").size(px(15.)).text_color(th.muted))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.goal_optimize.close();
                        this.goal_opt_active_other_qid = None;
                        this.agent_prefill_pending
                            .push((this.goal_opt_other_in.clone(), String::new()));
                        cx.notify();
                    }),
                )
                .into_any_element()
        });
        let dialog = goal_optimize_dialog_el(&state, locale, th, question_el, close_button, footer)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let mut scrim = div()
            .id("goal-opt-scrim")
            .absolute()
            .inset_0()
            .bg(hsla(0., 0., 0., 0.45))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.));
        if can_dismiss {
            scrim = scrim.on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.goal_optimize.close();
                    this.goal_opt_active_other_qid = None;
                    this.agent_prefill_pending.push((this.goal_opt_other_in.clone(), String::new()));
                    cx.notify();
                }),
            );
        }
        Some(scrim.child(dialog).into_any_element())
    }

    pub fn restore_panel_tab_focus(
        dom: &mut dyn crate::apps::desktop::src::renderer::components::panel::tabCloseFocus::FocusDom,
    ) -> bool {
        crate::apps::desktop::src::renderer::components::panel::tabCloseFocus::focus_after_tab_close(dom)
    }

    pub fn new_fullscreen_tracker(
        bridge: Option<&mut impl crate::apps::desktop::src::renderer::composables::useFullscreen::FullscreenBridge>,
    ) -> crate::apps::desktop::src::renderer::composables::useFullscreen::FullscreenTracker {
        crate::apps::desktop::src::renderer::composables::useFullscreen::create_fullscreen_tracker(bridge)
    }

    pub fn stop_session_longtask_watch(
        watcher: &mut crate::apps::desktop::src::renderer::composables::useSessionBusyLongtasks::SessionBusyLongtasks<'_>,
    ) {
        watcher.stop_watching();
    }

    pub fn record_transcript_stability_event(
        ctrl: &mut crate::apps::desktop::src::renderer::composables::useTranscriptStabilityProbe::TranscriptStabilityController,
        host: &mut impl crate::apps::desktop::src::renderer::composables::useTranscriptStabilityProbe::TranscriptStabilityHost,
        event: Value,
    ) {
        ctrl.log_event(host, event);
    }

    pub fn telemetry_approval_decision(
        action: &str,
        selected_label: Option<&str>,
    ) -> crate::apps::desktop::src::renderer::lib::approvalTelemetry::ApprovalDecisionName {
        crate::apps::desktop::src::renderer::lib::approvalTelemetry::approval_decision_name(
            action,
            selected_label,
        )
    }

    pub fn format_ws_switch_failure(
        outcome: &crate::apps::desktop::src::renderer::lib::workspaceSwitchToast::FailedSwitchOutcome,
        t_fn: &impl Fn(&str) -> String,
    ) -> Option<Value> {
        crate::apps::desktop::src::renderer::lib::workspaceSwitchToast::workspace_switch_failure_toast(
            outcome,
            t_fn,
        )
    }
}
