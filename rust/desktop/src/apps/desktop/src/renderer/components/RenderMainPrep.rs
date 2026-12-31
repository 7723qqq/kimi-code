#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use super::RenderPrepared::MainPrepared;

impl Desktop {
    pub(crate) fn render_main_prepared(&mut self, th: Theme, base_text_style: &TextStyle, window: &mut Window, cx: &mut Context<Self>, is_mobile: bool, agent_tabs_el: Option<AnyElement>, turn_rows: Vec<AnyElement>, toc_el: AnyElement) -> MainPrepared {
        let approval_card: Option<AnyElement> = self.approval_card_el(th, &base_text_style, window, cx);
        let vw = f32::from(window.viewport_size().width);
        let vh = f32::from(window.viewport_size().height);
        let side_w = if self.sidebar_collapsed {
            0.0
        } else {
            let cap = (vw - (320.0 + if self.panel_open { 320.0 } else { 0.0 })).max(220.0).min(480.0);
            self.sidebar_width.clamp(220.0, cap)
        };
        let avail_main = (vw - side_w).max(320.0);
        let panel_cap = (avail_main - 320.0).max(320.0);
        let panel_w = if self.panel_expanded {
            panel_cap
        } else if self.preview_width > 0.0 {
            self.preview_width.clamp(320.0, panel_cap)
        } else {
            (avail_main / 2.0).clamp(320.0, panel_cap)
        };
        let header_w = vw - side_w - if self.panel_open { panel_w } else { 0.0 };
        let narrow_header = header_w <= 720.0;
        let turns_empty = match self.view.get("turns").and_then(Value::as_array) {
            Some(a) => a.is_empty(),
            None => true,
        };
        let show_empty = turns_empty && (self.loaded || self.selected.is_none());
        let show_empty_state = show_empty || (self.starting && turns_empty);
        if self.wt_branches_root.is_empty() {
            let root0 = workspace_root();
            self.wt_branches_root = root0.clone();
            let _ = self.cmd_tx.send(UiCmd::FetchGitBranches(root0));
        }
        if !self.cc_fetch_claimed {
            self.cc_fetch_claimed = true;
            for name in [
                "effort_switch_confirm",
                "model_switch_confirm",
                "estimated_cache_duration",
                "client_upgrade_policy",
            ] {
                let _ = self
                    .cmd_tx
                    .send(UiCmd::ClientConfigFetch(name.to_string()));
            }
            let _ = self.cmd_tx.send(UiCmd::ConfigModelsFetch);
            self.cc_cache_fetching = true;
        }
        if !self.cc_cache_fetching {
            let stale = match self.cc_cache_at {
                Some(at) => at.elapsed() > std::time::Duration::from_secs(300),
                None => true,
            };
            if stale && self.cc_fetch_claimed {
                self.cc_cache_fetching = true;
                let _ = self
                    .cmd_tx
                    .send(UiCmd::ClientConfigFetch("estimated_cache_duration".to_string()));
            }
        }
        let show_loading =
            !show_empty_state && self.selected.is_some() && !self.loaded && turns_empty && !self.starting;
        let max_rows =
            (((if self.composer_expanded { vh * 0.7 } else { vh / 4.0 }) / 20.0).floor().max(1.0)) as usize;
        let min_rows = if show_empty_state { 3 } else { 1 };
        let want_grow = (min_rows, max_rows.max(min_rows));
        if self.grow_cfg != want_grow {
            self.grow_cfg = want_grow;
            let input = self.input.clone();
            input.update(cx, |state, cx| {
                state.set_auto_grow(want_grow.0, want_grow.1, cx);
            });
        }
        let want_placeholder: String = if self.starting {
            t(self.locale(), "ph.composer.starting").to_string()
        } else if self.is_running && self.selected.is_some() {
            if self.running_send_steer {
                t(self.locale(), "ph.composer.running_steer_mod")
                    .replace("{mod}", if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" })
            } else {
                t(self.locale(), "ph.composer.running").to_string()
            }
        } else if self.goal_armed {
            t(self.locale(), "ph.composer.goal").to_string()
        } else if self.current_plan_mode() {
            t(self.locale(), "ph.composer.plan").to_string()
        } else {
            t(self.locale(), "ph.composer.hints").to_string()
        };
        if self.input.read(cx).presentation().placeholder().to_string() != want_placeholder {
            let input = self.input.clone();
            let w = &mut *window;
            input.update(cx, |state, cx| {
                state.set_placeholder(want_placeholder, w, cx);
            });
        }

        let composer_card: AnyElement = self.composer_card(th, window, cx);
        let wt_card_el: Option<AnyElement> = self.wt_card_el(th, cx);

        let content_main: AnyElement = self.content_main_el(th, window, cx, show_empty_state, show_loading, turn_rows, toc_el, agent_tabs_el, composer_card, wt_card_el, approval_card, vw, vh);
        let is_maximized = window.is_maximized();
        let tm_items: [&[(&str, &str, &str, &str)]; 4] = [
            &[
                ("tm.new_terminal", "newTerminal", "", ""),
                ("tm.new_browser_tab", "newBrowserTab", "Ctrl+T", ""),
                ("tm.new_chat", "newChat", "Ctrl+N", ""),
                ("", "sep", "", ""),
                ("tm.open_folder", "openFolder", "Ctrl+O", ""),
                ("sep", "sep", "", ""),
                ("tm.close_window", "closeWindow", "Ctrl+W", ""),
                ("tm.settings", "openSettings", "Ctrl+,", ""),
                ("sep", "sep", "", ""),
                ("tm.quit", "quit", "", ""),
            ],
            &[
                ("tm.undo", "undo", "Ctrl+Z", ""),
                ("tm.redo", "redo", "Ctrl+Y", ""),
                ("sep", "sep", "", ""),
                ("tm.cut", "cut", "Ctrl+X", ""),
                ("tm.copy", "copy", "Ctrl+C", ""),
                ("tm.paste", "paste", "Ctrl+V", ""),
                ("tm.delete", "delete", "", ""),
                ("sep", "sep", "", ""),
                ("tm.select_all", "selectAll", "Ctrl+A", ""),
            ],
            &[
                ("tm.reload_page", "reloadPage", "Ctrl+R", ""),
                ("tm.browser_address", "browserAddress", "Ctrl+L", ""),
                ("sep", "sep", "", ""),
                ("tm.reset_zoom", "zoomReset", "", ""),
                ("tm.zoom_in", "zoomIn", "", ""),
                ("tm.zoom_out", "zoomOut", "", ""),
                ("sep", "sep", "", ""),
                ("tm.toggle_terminal", "toggleTerminal", "Ctrl+`", ""),
                ("sep", "sep", "", ""),
                ("tm.toggle_fullscreen", "toggleFullscreen", "", ""),
            ],
            &[
                ("tm.check_updates", "checkUpdates", "", ""),
                ("tm.retry_connection", "retryConnection", "", ""),
                ("sep", "sep", "", ""),
                ("tm.docs", "openDocs", "", ""),
                ("tm.feedback", "openFeedback", "", ""),
                ("tm.console", "openConsole", "", ""),
                ("sep", "sep", "", ""),
                ("tm.export_diagnostics", "exportDiagnostics", "", ""),
                ("tm.open_logs_folder", "openLogsFolder", "", ""),
                ("sep", "sep", "", ""),
                ("tm.about", "about", "", ""),
            ],
        ];
        let titlebar_menus: Vec<AnyElement> = ["tb.file", "tb.edit", "tb.view", "tb.help"]
            .iter()
            .enumerate()
            .map(|(ix, key)| {
                let label = t(self.locale(), key);
                let is_open = self.titlebar_menu_open == Some(ix);
                let mut wrap = div()
                    .id(("titlebar-menu", ix))
                    .relative()
                    .flex_none()
                    .child(
                        div()
                            .h(px(32.))
                            .px(px(12.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .cursor_pointer()
                            .when(is_open, |d| d.bg(th.hover).text_color(th.text))
                            .hover(|d| d.bg(th.hover))
                            .child(label)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    if this.titlebar_menu_open == Some(ix) {
                                        this.titlebar_menu_open = None;
                                    } else {
                                        this.titlebar_menu_open = Some(ix);
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                if is_open {
                    let mut dd = div()
                        .w(px(230.))
                        .rounded(px(12.))
                        .border(px(1.))
                        .border_color(th.line)
                        .bg(th.bg)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .py(px(4.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_this, _ev, _w, cx| {
                                cx.stop_propagation();
                            }),
                        );
                    for (iix, (item_key, action, hint, kind)) in tm_items[ix].iter().enumerate() {
                        if *action == "sep" {
                            dd = dd.child(div().h(px(1.)).w_full().bg(th.line).my_1());
                            continue;
                        }
                        let disabled = *kind == "disabled";
                        let act_owned = action.to_string();
                        dd = dd.child(
                            div()
                                .id(("tm-item", ix * 16 + iix))
                                .h(px(30.))
                                .px(px(12.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .rounded(px(4.))
                                .when(!disabled, |d| d.cursor_pointer().hover(|d| d.bg(th.hover)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(if disabled { th.faint } else { th.text })
                                        .child(t(self.locale(), item_key)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.))
                                        .text_color(th.faint)
                                        .child(match *action {
                                            "newChat" => self.menu_accel_label("newSession", "mod+n"),
                                            "openFolder" => self.menu_accel_label("openFolder", "mod+o"),
                                            "openSettings" => self.menu_accel_label("openSettings", "mod+,"),
                                            "toggleTerminal" => self.menu_accel_label("toggleTerminal", "ctrl+`"),
                                            "closeWindow" => self.menu_accel_label("closeSessionView", "mod+w"),
                                            _ => hint.to_string(),
                                        }),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, window, cx| {
                                        if disabled {
                                            return;
                                        }
                                        this.titlebar_menu_open = None;
                                        this.tm_run_action(&act_owned, window, cx);
                                        cx.notify();
                                    }),
                                ),
                        );
                    }
                    wrap = wrap.child(
                        div()
                            .absolute()
                            .top(px(34.))
                            .left_0()
                            .child(dd),
                    );
                }
                wrap.into_any_element()
            })
            .collect();

        let session_menu_card: AnyElement = self.session_menu_card_el(th, cx);
        let openin_menu_card: AnyElement = self.openin_menu_card_el(th, cx);
        let find_bar: AnyElement = self.find_bar_el(th, cx);
        let search_overlay: AnyElement = self.search_overlay_el(th, cx);
        let help_overlay: AnyElement = self.help_overlay_el(th, window, cx);
        if self.panel_open {
            self.panel_reconcile_page();
            match self.panel_page {
                PanelPage::Files => self.files_init_for_selected(),
                PanelPage::Terminal => {
                    let tsize = terminal_font_size();
                    let row_h = tsize * 1.1;
                    if self.terminal_dock_right || self.panel_expanded {
                        let cols = (((panel_w - 24.0) / (tsize * 0.6)) as i64).clamp(20, 300) as u16;
                        let rows = (((vh - TITLEBAR_H - PANEL_HEAD_H - 49.0) / row_h) as i64).clamp(5, 200) as u16;
                        self.ensure_terminal(cols, rows);
                    } else {
                        let conv_w = (vw - side_w - panel_w).max(320.0);
                        let cols = (((conv_w - 24.0) / (tsize * 0.6)) as i64).clamp(20, 300) as u16;
                        let term_h = self.clamp_terminal_height(vh, self.term_panel_height);
                        let rows = (((term_h - 49.0) / row_h) as i64).clamp(5, 200) as u16;
                        self.ensure_terminal(cols, rows);
                    }
                }
                _ => {}
            }
        } else if self.terminal_focused {
            self.terminal_focused = false;
        }
        let panel_files_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Files
        {
            Some(self.panel_files_page(th, &base_text_style, cx))
        } else {
            None
        };
        let right_terminal_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Terminal
            && (self.terminal_dock_right || self.panel_expanded)
        {
            Some(self.panel_terminal_page(th, cx))
        } else {
            None
        };
        let panel_terminal_el: Option<AnyElement> = if self.terminal_bottom_open() {
            Some(self.panel_terminal_page(th, cx))
        } else {
            None
        };
        let bottom_terminal_el: Option<AnyElement> = if self.terminal_bottom_open() {
            let term_h = self.clamp_terminal_height(vh, self.term_panel_height);
            let term_max = self.terminal_height_max(vh);
            let resize_aria = self.tr("terminal.resizeAria").to_string();
            let panel_aria = self.tr("terminal.panelAria").to_string();
            Some(
                div()
                    .id("terminal-panel")
                    .role(Role::Region)
                    .aria_label(panel_aria)
                    .relative()
                    .flex()
                    .flex_col()
                    .w_full()
                    .flex_none()
                    .h(px(term_h))
                    .bg(th.bg)
                    .border_t(px(1.))
                    .border_color(th.line)
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _w, cx| {
                        cx.stop_propagation();
                        if this.term_tabs.is_empty() || this.term_exited.is_some() {
                            return;
                        }
                        let mut text = String::new();
                        for p in paths.paths() {
                            let s = p.to_string_lossy().to_string();
                            if !text.is_empty() {
                                text.push(' ');
                            }
                            if s.contains(char::is_whitespace) {
                                text.push('"');
                                text.push_str(&s.replace('"', ""));
                                text.push('"');
                            } else {
                                text.push_str(&s);
                            }
                        }
                        if !text.is_empty() {
                            this.write_terminal(text.as_bytes());
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("terminal-resize-handle")
                            .w_full()
                            .h(px(5.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .cursor_row_resize()
                            .group("terminal-resize-group")
                            .role(Role::Splitter)
                            .aria_label(resize_aria)
                            .aria_orientation(Orientation::Horizontal)
                            .aria_numeric_value(term_h as f64)
                            .aria_min_numeric_value(120.0)
                            .aria_max_numeric_value(term_max as f64)
                            .track_focus(&self.terminal_resize_focus)
                            .tab_stop(true)
                            .child(
                                crate::apps::desktop::src::renderer::components::terminal::TerminalResizeHandle::terminal_resize_handle_el(
                                    &crate::apps::desktop::src::renderer::components::terminal::TerminalResizeHandle::Props::default(),
                                    self.dragging_terminal,
                                )
                                .bg(if self.dragging_terminal {
                                    th.line_strong
                                } else {
                                    hsla(0.0, 0.0, 0.0, 0.0)
                                })
                                .group_hover("terminal-resize-group", |d| d.bg(th.selected)),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.dragging_terminal = true;
                                    this.terminal_focused = false;
                                    cx.notify();
                                }),
                            )
                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                                let ks = &ev.keystroke;
                                let key = if ks.key.eq_ignore_ascii_case("up")
                                    || ks.key.eq_ignore_ascii_case("arrowup")
                                {
                                    "ArrowUp"
                                } else if ks.key.eq_ignore_ascii_case("down")
                                    || ks.key.eq_ignore_ascii_case("arrowdown")
                                {
                                    "ArrowDown"
                                } else {
                                    return;
                                };
                                let win_h = f32::from(window.viewport_size().height);
                                let max_h = this.terminal_height_max(win_h) as f64;
                                let Some(next_h) = crate::apps::desktop::src::renderer::components::terminal::TerminalResizeHandle::next_height_for_key(
                                    this.term_panel_height as f64,
                                    120.0,
                                    max_h,
                                    key,
                                    ks.modifiers.shift,
                                ) else {
                                    return;
                                };
                                cx.stop_propagation();
                                this.term_panel_height = this.clamp_terminal_height(
                                    win_h,
                                    next_h as f32,
                                );
                                this.tm_write_pref(
                                    "kimi-web.terminal-panel-height",
                                    json!(this.term_panel_height),
                                );
                                cx.notify();
                            })),
                    )
                    .child(panel_terminal_el.unwrap_or_else(|| div().into_any_element()))
                    .into_any_element(),
            )
        } else {
            None
        };
        let panel_activity_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Activity
        {
            Some(self.panel_activity_page(th, cx))
        } else {
            None
        };
        let panel_browser_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Browser
        {
            Some(self.panel_browser_page(th, window, cx))
        } else {
            None
        };
        let panel_changes_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Changes
        {
            Some(self.panel_changes_page(th, cx))
        } else {
            None
        };
        let panel_sidechat_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::SideChat
        {
            Some(self.panel_sidechat_page(th, cx))
        } else {
            None
        };
        let panel_context_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Context
        {
            Some(self.panel_context_page(th, cx))
        } else {
            None
        };
        let panel_settings_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Settings
        {
            Some(self.panel_settings_page(th, cx))
        } else {
            None
        };
        let panel_file_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::File
        {
            Some(self.panel_file_page(th, &base_text_style, cx))
        } else {
            None
        };
        let panel_turndiff_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::TurnDiff
        {
            Some(self.panel_turndiff_page(th, cx))
        } else {
            None
        };
        let panel_compaction_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::Compaction
        {
            Some(self.panel_compaction_page(th, &base_text_style, cx))
        } else {
            None
        };
        let panel_agent_el: Option<AnyElement> = if self.panel_open
            && self.panel_page == PanelPage::AgentPanel
        {
            Some(self.panel_agent_page(th, cx))
        } else {
            None
        };

        let media_viewer_el: Option<AnyElement> = self.media_viewer_el(th, window, cx);
        let screenshot_overlay_el: Option<AnyElement> = self.screenshot_overlay_el(th, window, cx);
        let mobile_topbar_el: Option<AnyElement> = if is_mobile {
            Some(self.mobile_topbar_el(th, cx))
        } else {
            None
        };
        let mobile_switcher_el: Option<AnyElement> =
            if is_mobile && self.show_mobile_switcher {
                Some(self.mobile_switcher_sheet_el(th, cx))
            } else {
                None
            };
        let mobile_settings_el: Option<AnyElement> =
            if is_mobile && self.show_mobile_settings {
                Some(self.mobile_settings_sheet_el(th, cx))
            } else {
                None
            };
        MainPrepared {
            vw, vh, side_w, panel_w, narrow_header, show_empty_state, show_loading,
            content_main, is_maximized, titlebar_menus,
            session_menu_card, openin_menu_card, find_bar, search_overlay, help_overlay,
            panel_activity_el, panel_files_el, bottom_terminal_el, right_terminal_el, panel_browser_el, panel_changes_el,
            panel_sidechat_el, panel_context_el, panel_settings_el, panel_file_el,
            panel_turndiff_el, panel_compaction_el, panel_agent_el, media_viewer_el,
            screenshot_overlay_el, mobile_topbar_el, mobile_switcher_el, mobile_settings_el,
        }
    }
}
