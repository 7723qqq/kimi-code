#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    pub(crate) fn render_sidebar_rows(&mut self, th: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tab_btn = |label: &'static str, tab: SideTab, ix: usize, this: &Desktop, cx: &mut Context<Self>| tab_btn(label, tab, ix, th, this, cx);

        let filtered: Vec<&SessionRow> = self
            .sessions
            .iter()
            .filter(|s| match self.side_tab {
                SideTab::Running => !s.archived,
                SideTab::Done => s.archived,
                SideTab::Projects => true,
            })
            .collect();
        let mut groups: Vec<(String, Vec<&SessionRow>)> = Vec::new();
        for s in &filtered {
            if self.side_tab == SideTab::Running && self.pinned.contains(&s.id) {
                continue;
            }
            let key = if s.workspace_root.is_empty() { s.cwd.clone() } else { s.workspace_root.clone() };
            let norm = normalize_ws_key(&key);
            match groups.iter_mut().find(|(k, _)| normalize_ws_key(k) == norm) {
                Some((_, rows)) => rows.push(s),
                None => groups.push((key, vec![s])),
            }
        }
        for (_, grows) in &mut groups {
            grows.sort_by(|a, b| parse_iso_secs(&b.updated_at).cmp(&parse_iso_secs(&a.updated_at)));
        }
        groups.sort_by(|a, b| {
            let ma = a.1.first().map(|r| parse_iso_secs(&r.updated_at)).unwrap_or(None);
            let mb = b.1.first().map(|r| parse_iso_secs(&r.updated_at)).unwrap_or(None);
            mb.cmp(&ma)
        });

        let flat_mode = self.list_mode_flat && self.side_tab != SideTab::Projects;
        if flat_mode {
            let mut all: Vec<&SessionRow> = filtered.iter().copied().collect();
            if self.side_tab == SideTab::Running {
                all.retain(|s| !self.pinned.contains(&s.id));
            }
            all.sort_by(|a, b| {
                parse_iso_secs(&b.updated_at).cmp(&parse_iso_secs(&a.updated_at))
            });
            groups = if all.is_empty() {
                Vec::new()
            } else {
                vec![(String::new(), all)]
            };
        }

        let mut group_rows: Vec<AnyElement> = Vec::new();
        if self.side_tab == SideTab::Running {
            let pinned_rows: Vec<&SessionRow> = self
                .pinned
                .iter()
                .filter_map(|pid| {
                    self.sessions
                        .iter()
                        .find(|s| !s.archived && &s.id == pid)
                })
                .collect();
            if !pinned_rows.is_empty() {
                group_rows.push(
                    div()
                        .px(px(8.))
                        .pt(px(6.))
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(t(self.locale(), "sidebar.pinned"))
                        .into_any_element(),
                );
                for (pix, s) in pinned_rows.iter().enumerate() {
                    let pid = s.id.clone();
                    let ptitle = if s.title.is_empty() {
                        "(无标题)".to_string()
                    } else {
                        s.title.clone()
                    };
                    let ptime = time_hhmm(&s.updated_at);
                    group_rows.push(
                        div()
                            .id(("pinned-row", pix))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .hover(|d| d.bg(th.hover))
                            .cursor_pointer()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(
                                        if self.selected.as_deref() == Some(pid.as_str()) {
                                            th.text
                                        } else {
                                            th.muted
                                        },
                                    )
                                    .child(ptitle),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(th.faint)
                                    .child(ptime),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.open_session(pid.clone(), cx);
                                }),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        let mut session_ix: usize = 0;
        if self.side_tab == SideTab::Projects {
            for (gi, (key, rows)) in groups.iter().enumerate() {
                let ws_key = key.clone();
                let count = rows.len();
                group_rows.push(
                    div()
                        .id(("workspace-row", gi))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .hover(|d| d.bg(th.hover))
                        .cursor_pointer()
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
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .whitespace_nowrap()
                                        .text_size(px(13.))
                                        .line_height(px(16.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.muted)
                                        .child(path_basename(key)),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(th.faint)
                                .child(count.to_string()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.side_tab = SideTab::Running;
                                this.list_mode_flat = false;
                                this.sessions_section_collapsed = false;
                                this.show_view_menu = false;
                                this.collapsed_groups.remove(&ws_key);
                                this.highlight_ws = Some(ws_key.clone());
                                this.pending_locate_ws = Some(ws_key.clone());
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
            }
        } else {
            for (gi, (key, rows)) in groups.iter().enumerate() {
                let group_collapsed = self.collapsed_groups.contains(key.as_str());
                let group_count = rows.len();
                let gh_group = format!("workspace-group-{gi}");
                let toggle_key = key.clone();
                let add_key = key.clone();
                if !flat_mode {
                group_rows.push(
                    div()
                        .id(("group-header", gi))
                        .relative()
                        .when(
                            self.highlight_ws.as_deref() == Some(key.as_str()),
                            |d| d.bg(th.accent_soft),
                        )
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .hover(|d| d.bg(th.hover))
                        .cursor_pointer()
                        .group(gh_group.clone())
                        .when(self.side_tab == SideTab::Done, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(th.faint)
                                    .child(group_count.to_string()),
                            )
                        })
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
                                .child(if group_collapsed { "🗁" } else { "🗀" }),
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
                                        .line_height(px(16.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.muted)
                                        .child(path_basename(key)),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .right_0()
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .opacity(0.)
                                .group_hover(gh_group.clone(), |d| d.opacity(1.))
                                .child(
                                    div()
                                        .id(("group-new", gi))
                                        .w(px(26.))
                                        .h(px(26.))
                                        .rounded(px(6.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_none()
                                        .text_size(px(15.))
                                        .text_color(th.muted)
                                        .hover(|d| d.bg(th.hover))
                                        .cursor_pointer()
                                        .child("+")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                let _ = this
                                                    .cmd_tx
                                                    .send(UiCmd::NewSessionIn(
                                                        add_key.clone(),
                                                        this.swarm_on,
                                                        this.tower_on,
                                                        this.new_session_worktree_request_for(&add_key),
                                                    ));
                                                this.status = "创建会话…".into();
                                                cx.notify();
                                            }),
                                        ),
                                )
                                .child({
                                    let menu_key = key.clone();
                                    div()
                                        .id(("group-more", gi))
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
                                        .child("⋯")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                if this.ws_menu_for.as_deref() == Some(menu_key.as_str()) {
                                                    this.ws_menu_for = None;
                                                } else {
                                                    this.ws_menu_for = Some(menu_key.clone());
                                                }
                                                cx.notify();
                                            }),
                                        )
                                }
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                if this.collapsed_groups.contains(&toggle_key) {
                                    this.collapsed_groups.remove(&toggle_key);
                                } else {
                                    this.collapsed_groups.insert(toggle_key.clone());
                                }
                                this.save_ui_state();
                                this.ui_pref_note_collapsed();
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                );
                }
                if self.ws_menu_for.as_deref() == Some(key.as_str()) {
                    let menu_ws = rows.first().map(|r| r.workspace_id.clone()).unwrap_or_default();
                    let menu_root = key.clone();
                    let mut menu_row = div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(24.))
                        .py(px(4.));
                    if !menu_ws.is_empty() {
                        let trust_ws = menu_ws.clone();
                        let trust_root = menu_root.clone();
                        menu_row = menu_row.child(
                            div()
                                .id("ws-menu-trust")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .hover(|d| d.bg(th.hover))
                                .child(self.tr("ws.trust"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        this.set_workspace_trust_by_root(
                                            trust_root.clone(),
                                            Some(trust_ws.clone()),
                                            true,
                                            cx,
                                        );
                                    }),
                                ),
                        );
                        let untrust_ws = menu_ws.clone();
                        let untrust_root = menu_root.clone();
                        menu_row = menu_row.child(
                            div()
                                .id("ws-menu-untrust")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .hover(|d| d.bg(th.hover))
                                .child(self.tr("ws.untrust"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        this.set_workspace_trust_by_root(
                                            untrust_root.clone(),
                                            Some(untrust_ws.clone()),
                                            false,
                                            cx,
                                        );
                                    }),
                                ),
                        );
                        let primary_ws = menu_ws.clone();
                        let primary_root = menu_root.clone();
                        menu_row = menu_row.child(
                            div()
                                .id("ws-menu-primary")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .hover(|d| d.bg(th.hover))
                                .child(self.tr("ws.set_primary"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        this.settings_act(
                                            "workspaces",
                                            "POST",
                                            format!("/api/v1/workspaces/{}/primary", url_escape_segment(&primary_ws)),
                                            Some(json!({ "path": primary_root })),
                                            cx,
                                        );
                                    }),
                                ),
                        );
                        let delete_ws = menu_ws.clone();
                        menu_row = menu_row.child(
                            div()
                                .id("ws-menu-delete")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.danger)
                                .hover(|d| d.bg(th.hover))
                                .child(self.tr("common.delete"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        cx.stop_propagation();
                                        this.settings_act(
                                            "workspaces",
                                            "DELETE",
                                            format!("/api/v1/workspaces/{}", url_escape_segment(&delete_ws)),
                                            None,
                                            cx,
                                        );
                                    }),
                                ),
                        );
                    }
                    group_rows.push(menu_row.into_any_element());
                }
                if group_collapsed {
                    continue;
                }
                let group_expanded = self.expanded_groups.contains(key.as_str());
                let visible_count = if group_expanded {
                    rows.len()
                } else {
                    rows.len().min(GROUP_INITIAL_COUNT)
                };
                for s in rows.iter().take(visible_count) {
                    let row_ix = session_ix;
                    session_ix += 1;
                    let is_sel = self.selected.as_deref() == Some(s.id.as_str());
                    let is_pinned = self.pinned.iter().any(|p| p == &s.id);
                    let is_unread =
                        self.unread.get(&s.id).copied().unwrap_or(false) && !s.busy;
                    let id = s.id.clone();
                    let pin_id = s.id.clone();
                    let arch_id = s.id.clone();
                    let row_group = format!("session-row-{row_ix}");
                    let right_slot = if s.busy {
                        div()
                            .min_w(px(26.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(16.))
                                    .text_color(th.accent)
                                    .child("◌"),
                            )
                    } else if is_unread {
                        div()
                            .min_w(px(26.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(th.accent))
                    } else {
                        div()
                            .min_w(px(26.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(
                                div()
                                    .pt(px(1.))
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight(475.))
                                    .text_color(th.faint)
                                    .child(fmt_relative(&s.updated_at, self.locale())),
                            )
                    };
                    let mut row_inner = div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_start()
                                .gap(px(6.))
                                .child(div().w(px(16.)).flex_none())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .whitespace_nowrap()
                                                .text_size(px(13.))
                                                .line_height(px(16.))
                                                .font_weight(FontWeight(450.))
                                                .text_color(th.text)
                                                .child(s.title.clone()),
                                        ),
                                )
                                .child(right_slot.group_hover(row_group.clone(), |d| d.opacity(0.))),
                        );
                    if is_pinned || s.pr_number > 0 || s.wt_tag_key().is_some() {
                        let mut sub = div()
                            .mt(px(4.))
                            .pl(px(22.))
                            .flex()
                            .items_center()
                            .gap_1();
                        if is_pinned {
                            sub = sub.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .whitespace_nowrap()
                                            .text_size(px(12.))
                                            .line_height(px(16.))
                                            .text_color(th.faint)
                                            .child(path_basename(key)),
                                    ),
                            );
                        } else {
                            sub = sub.child(div().flex_1());
                        }
                        if let Some(wt_key) = s.wt_tag_key() {
                            let (wt_bd, wt_bg, wt_fg) = if s.wt_invalid() {
                                (th.danger_bd, th.danger_soft, th.danger)
                            } else if s.wt_setting_up() {
                                (th.warning_bd, th.warning_soft, th.warning)
                            } else {
                                (th.line, th.sunken, th.muted)
                            };
                            sub = sub.child(
                                div()
                                    .flex_none()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(px(6.))
                                    .border(px(0.5))
                                    .border_color(wt_bd)
                                    .bg(wt_bg)
                                    .text_size(px(11.))
                                    .line_height(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(wt_fg)
                                    .child(t(self.locale(), wt_key)),
                            );
                        }
                        if s.pr_number > 0 {
                            let (pr_bg, pr_bd, pr_fg) = match s.pr_state.as_str() {
                                "open" => (th.success_soft, th.success_bd, th.success),
                                "merged" => (th.accent_soft, th.accent, th.accent),
                                _ => (th.sunken, th.line, th.muted),
                            };
                            sub = sub.child(
                                div()
                                    .flex_none()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(px(6.))
                                    .border(px(0.5))
                                    .border_color(pr_bd)
                                    .bg(pr_bg)
                                    .text_size(px(11.))
                                    .line_height(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(pr_fg)
                                    .child(format!("#{}", s.pr_number)),
                            );
                        }
                        row_inner = row_inner.child(sub);
                    }
                    group_rows.push(
                        div()
                            .id(("session", row_ix))
                            .relative()
                            .mt(px(2.))
                            .px(px(8.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .when(is_sel, |d| d.bg(th.selected_soft))
                            .hover(|d| d.bg(th.hover))
                            .group(row_group.clone())
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(row_inner),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right(px(5.))
                                    .top_0()
                                    .bottom_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .opacity(0.)
                                    .group_hover(row_group.clone(), |d| d.opacity(1.))
                                    .when(self.side_tab != SideTab::Done, |d| {
                                        d.child(
                                            div()
                                                .id(("session-pin", row_ix))
                                                .w(px(26.))
                                                .h(px(26.))
                                                .rounded(px(6.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .flex_none()
                                                .text_size(px(14.))
                                                .text_color(if is_pinned { th.accent } else { th.muted })
                                                .hover(|d| d.bg(th.hover))
                                                .cursor_pointer()
                                                .child("⌖")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        cx.stop_propagation();
                                                        this.toggle_pin(&pin_id, cx);
                                                    }),
                                                ),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(("session-archive", row_ix))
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
                                            .child(if self.side_tab == SideTab::Done { "↩" } else { "▭" })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev, _w, cx| {
                                                    cx.stop_propagation();
                                                    if this.side_tab == SideTab::Done {
                                                        let _ = this.cmd_tx.send(UiCmd::RestoreSession(arch_id.clone()));
                                                    } else {
                                                        this.archive_session(arch_id.clone(), cx);
                                                    }
                                                }),
                                            ),
                                    ),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.open_session(id.clone(), cx);
                                }),
                            )
                            .into_any_element(),
                    );
                }
                if rows.len() > GROUP_INITIAL_COUNT {
                    let more_key = key.clone();
                    let expanded_now = group_expanded;
                    group_rows.push(
                        div()
                            .id(("group-show-more", gi))
                            .pl(px(22.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(8.))
                                    .py(px(8.))
                                    .rounded(px(6.))
                                    .hover(|d| d.bg(th.hover))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(th.muted)
                                    .child(if expanded_now { "⌃" } else { "⌄" })
                                    .child(t(
                                        self.locale(),
                                        if expanded_now {
                                            "sidebar.show_less"
                                        } else {
                                            "sidebar.show_more"
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            if this.expanded_groups.contains(&more_key) {
                                                this.expanded_groups.remove(&more_key);
                                            } else {
                                                this.expanded_groups.insert(more_key.clone());
                                            }
                                            cx.notify();
                                        }),
                                    ),
                            )
                            .into_any_element(),
                    );
                }
            }
        }

        let mut scroll_rows: Vec<AnyElement> = Vec::new();
        if groups.is_empty() && group_rows.is_empty() {
            let empty_text = match self.side_tab {
                SideTab::Done => t(self.locale(), "sidebar.no_done_sessions"),
                SideTab::Projects => t(self.locale(), "sidebar.no_workspaces"),
                SideTab::Running => t(self.locale(), "sidebar.no_open_sessions"),
            };
            scroll_rows.push(
                div()
                    .px(px(12.))
                    .py(px(16.))
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(empty_text)
                    .into_any_element(),
            );
        }
        if !groups.is_empty() {
            let section_title = match self.side_tab {
                SideTab::Done => t(self.locale(), "sidebar.tab_done"),
                SideTab::Running if flat_mode => t(self.locale(), "sidebar.sessions_header"),
                _ => t(self.locale(), "sidebar.workspaces"),
            };
            let all_collapsed = groups
                .iter()
                .all(|(k, _)| self.collapsed_groups.contains(k.as_str()));
            let fold_key_set: Vec<String> = groups.iter().map(|(k, _)| k.clone()).collect();
            let section_collapsed = self.sessions_section_collapsed;
            scroll_rows.push(
                div()
                    .id("sidebar-section-header")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(8.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(th.faint)
                                    .child(section_title),
                            )
                            .child(
                                div()
                                    .w(px(16.))
                                    .h(px(16.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .text_color(th.faint)
                                    .child(if section_collapsed { "›" } else { "⌄" }),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    this.sessions_section_collapsed =
                                        !this.sessions_section_collapsed;
                                    this.save_ui_state();
                                    this.ui_pref_note_view_state();
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(div().flex_1())
                    .when(!flat_mode, |hdr| {
                        hdr.child(
                        div()
                            .id("section-collapse-all")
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
                            .child(if all_collapsed { "⌄" } else { "⌃" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    let every = !fold_key_set.is_empty()
                                        && fold_key_set
                                            .iter()
                                            .all(|k| this.collapsed_groups.contains(k));
                                    if every {
                                        this.collapsed_groups.clear();
                                    } else {
                                        for k in &fold_key_set {
                                            this.collapsed_groups.insert(k.clone());
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                    )
                    })
                    .child(
                        div()
                            .id("section-new-workspace")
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
                            .child("+")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.open_settings_section("workspaces", cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("section-view-switch")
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
                            .child("▦")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.show_view_menu = !this.show_view_menu;
                                    cx.notify();
                                }),
                            ),
                    )
                    .into_any_element(),
            );
        }
        if !self.sessions_section_collapsed {
            scroll_rows.extend(group_rows);
        }
        if self.side_tab != SideTab::Projects {
            if let Some(wk) = self.pending_locate_ws.clone() {
                let mut ix = 1usize;
                for (k, rows) in &groups {
                    if k == &wk {
                        self.sessions_scroll.scroll_to_top_of_item(ix);
                        break;
                    }
                    ix += 1;
                    if !self.collapsed_groups.contains(k) {
                        ix += if self.expanded_groups.contains(k) {
                            rows.len()
                        } else {
                            rows.len().min(GROUP_INITIAL_COUNT)
                        };
                        if rows.len() > GROUP_INITIAL_COUNT {
                            ix += 1;
                        }
                    }
                }
                self.pending_locate_ws = None;
            }
        }
        scroll_rows
    }
}

pub fn tab_btn(label: &'static str, tab: SideTab, ix: usize, th: Theme, this: &Desktop, cx: &mut Context<Desktop>) -> AnyElement {
            let active = this.side_tab == tab;
            let attention = tab != SideTab::Projects
                && this.sessions.iter().any(|s| {
                    (match tab {
                        SideTab::Running => !s.archived,
                        SideTab::Done => s.archived,
                        SideTab::Projects => false,
                    }) && this.unread.get(&s.id).copied().unwrap_or(false)
                        && !s.busy
                });
            div()
                .id(("side-tab", ix))
                .role(Role::Tab)
                .aria_selected(active)
                .flex_1()
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .when(active, |d| d.bg(th.raised).shadow_sm())
                .text_size(px(13.))
                .text_color(if active { th.text } else { th.muted })
                .when(attention, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .w(px(6.))
                            .h(px(6.))
                            .mr(px(4.))
                            .rounded_full()
                            .bg(th.accent),
                    )
                })
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        this.side_tab = tab;
                        this.save_ui_state();
                        cx.notify();
                    }),
                )
    .into_any_element()
}