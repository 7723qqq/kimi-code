#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

fn sidebar_pin_updates(selected: &std::collections::HashSet<String>, pinned: &[String]) -> (bool, Vec<String>) {
    let pin = !selected.iter().all(|id| pinned.contains(id));
    let mut changes: Vec<String> = selected.iter()
        .filter(|id| pinned.contains(id) != pin)
        .cloned().collect();
    changes.sort();
    (pin, changes)
}

impl Desktop {
    fn sidebar_delete_confirmation(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.sidebar_delete_pending.is_empty() {
            return None;
        }
        let titles = self.sidebar_delete_pending.iter().filter_map(|id| {
            self.sessions.iter().find(|session| &session.id == id)
                .map(|session| if session.title.is_empty() { session.id.clone() } else { session.title.clone() })
        }).collect::<Vec<_>>().join(", ");
        Some(div().flex().flex_col().gap_2().p(px(10.)).rounded(px(8.))
            .border_1().border_color(th.danger).bg(th.bg)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(div().text_size(px(12.)).text_color(th.danger)
                .child(t(self.locale(), "sidebar.deleteConfirmMessage").replace("{title}", &titles)))
            .child(div().flex().gap_2()
                .child(div().id("sidebar-delete-confirm").px_2().py_1().rounded(px(6.))
                    .bg(th.danger_soft).text_color(th.danger).cursor_pointer()
                    .child(t(self.locale(), "sidebar.deleteConfirmButton"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        let ids = std::mem::take(&mut this.sidebar_delete_pending);
                        if this.selected.as_ref().is_some_and(|id| ids.contains(id)) {
                            this.close_current_session_to_empty();
                        }
                        for id in ids {
                            let _ = this.cmd_tx.send(UiCmd::DeleteSession(id.clone(), false, false));
                            this.forget_session_tasks(&id);
                            this.clear_side_for_session(&id);
                            this.pinned.retain(|pinned| pinned != &id);
                            this.unread.remove(&id);
                            this.last_seen.remove(&id);
                            this.ui_pref_note_pin(&id);
                        }
                        this.sidebar_selected.clear();
                        this.sidebar_multi = false;
                        this.save_ui_state();
                        cx.notify();
                    })))
                .child(div().id("sidebar-delete-cancel").px_2().py_1().rounded(px(6.))
                    .text_color(th.muted).cursor_pointer()
                    .child(t(self.locale(), "common.cancel"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.sidebar_delete_pending.clear();
                        cx.notify();
                    }))))
            .into_any_element())
    }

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
        let visible_ids: Vec<String> = filtered.iter().map(|session| session.id.clone()).collect();
        self.sidebar_selected.retain(|id| visible_ids.contains(id));
        if self.side_tab == SideTab::Projects {
            self.sidebar_multi = false;
            self.sidebar_selected.clear();
        }
        if !self.sidebar_multi {
            self.sidebar_delete_pending.clear();
        }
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
        if self.side_tab == SideTab::Projects {
            if let Some(workspaces) = self.settings_data.get("workspaces").and_then(|data| data.get("items")).and_then(Value::as_array) {
                for workspace in workspaces {
                    if let Some(root) = workspace.get("root").and_then(Value::as_str).filter(|root| !root.is_empty()) {
                        if !groups.iter().any(|(key, _)| normalize_ws_key(key) == normalize_ws_key(root)) {
                            groups.push((root.to_string(), Vec::new()));
                        }
                    }
                }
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
                    crate::packages::app_components::src::sidebar::SidebarSectionHeader::sidebar_section_header_el(
                        &crate::packages::app_components::src::sidebar::SidebarSectionHeader::Props {
                            title: t(self.locale(), "sidebar.pinned").to_string(),
                            collapsed: false,
                            toggleLabel: String::new(),
                        },
                        th,
                    )
                    .into_any_element(),
                );
                let mut pinned_items: Vec<AnyElement> = Vec::new();
                for (pix, s) in pinned_rows.iter().enumerate() {
                    let pid = s.id.clone();
                    let ptitle = if s.title.is_empty() {
                        "(无标题)".to_string()
                    } else {
                        s.title.clone()
                    };
                    let ptime = time_hhmm(&s.updated_at);
                    let is_active = self.selected.as_deref() == Some(pid.as_str());
                    let is_unread = self.unread.get(&pid).copied().unwrap_or(false);
                    pinned_items.push(
                        div()
                            .id(("pinned-row", pix))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(8.))
                            .when(is_active, |d| {
                                d.bg(th.accent_soft)
                                    .border_l(px(2.))
                                    .border_color(th.accent)
                            })
                            .when(!is_active, |d| d.hover(|d| d.bg(th.hover)))
                            .cursor_pointer()
                            .when(self.sidebar_multi, |row| row.child(
                                div().w(px(16.)).flex_none().text_color(th.accent)
                                    .child(if self.sidebar_selected.contains(&s.id) { "☑" } else { "☐" }),
                            ))
                            .child(
                                crate::packages::app_components::src::SessionRow::session_row_el(
                                    &ptitle,
                                    is_active,
                                    is_unread,
                                    th,
                                )
                                .flex_1()
                                .min_w_0()
                                .bg(if is_active {
                                    th.accent_soft
                                } else {
                                    hsla(0.0, 0.0, 0.0, 0.0)
                                }),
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
                                    cx.stop_propagation();
                                    if this.sidebar_multi {
                                        if !this.sidebar_selected.remove(&pid) {
                                            this.sidebar_selected.insert(pid.clone());
                                        }
                                        this.sidebar_delete_pending.clear();
                                        cx.notify();
                                    } else {
                                        this.open_session(pid.clone(), cx);
                                    }
                                }),
                            )
                            .into_any_element(),
                    );
                }
                group_rows.push(
                    crate::packages::app_components::src::PinnedSessionList::pinned_session_list_el(
                        pinned_items,
                        th,
                    )
                    .into_any_element(),
                );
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
                        .rounded(px(8.))
                        .hover(|d| d.bg(th.hover))
                        .cursor_pointer()
                        .child(
                            crate::packages::app_components::src::WorkspaceIcon::workspace_icon_el(
                                "🗀",
                                None,
                                th,
                            )
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .bg(hsla(0.0, 0.0, 0.0, 0.0))
                            .text_size(px(14.)),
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
                if crate::packages::app_client::src::composables::useWorkspaceLifecycle::is_stored_active_workspace(
                    self.highlight_ws.as_deref(),
                    key.as_str(),
                    key.as_str(),
                ) {
                    let ws_name = path_basename(key);
                    let extra_dirs: Vec<String> = self
                        .settings_data
                        .get("workspaces")
                        .and_then(|d| d.get("items"))
                        .and_then(Value::as_array)
                        .and_then(|arr| {
                            arr.iter().find(|w| {
                                w.get("root")
                                    .and_then(Value::as_str)
                                    .map(|r| normalize_ws_key(r) == normalize_ws_key(key))
                                    .unwrap_or(false)
                            })
                        })
                        .and_then(|w| w.get("additional_dirs").and_then(Value::as_array))
                        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                        .unwrap_or_default();
                    let ws_branch: Option<String> = rows
                        .iter()
                        .find_map(|s| {
                            s.worktree
                                .as_ref()
                                .and_then(|w| w.get("branch"))
                                .and_then(Value::as_str)
                                .filter(|b| !b.is_empty())
                                .map(str::to_string)
                        });
                    let dirs = vec![crate::packages::app_components::src::worktree::SessionHoverCard::HoverDirectory {
                        path: key.clone(),
                        display_path: key.clone(),
                        name: ws_name.clone(),
                        primary: true,
                        missing: false,
                        worktree: ws_branch.is_some(),
                        base: None,
                        branch: ws_branch.clone(),
                        not_pushed: false,
                        pull_request: None,
                    }];
                    group_rows.push(
                        crate::packages::app_components::src::sidebar::WorkspaceDirectory::workspace_directory_el(
                            &ws_name,
                            key,
                            true,
                            th,
                        )
                        .into_any_element(),
                    );
                }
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
                        .rounded(px(8.))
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
                            crate::packages::app_components::src::WorkspaceIcon::workspace_icon_el(
                                if group_collapsed { "🗁" } else { "🗀" },
                                None,
                                th,
                            )
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .bg(hsla(0.0, 0.0, 0.0, 0.0))
                            .text_size(px(14.)),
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
                                        .rounded(px(7.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_none()
                                        .text_size(px(15.))
                                        .text_color(th.muted)
                                        .hover(|d| d.bg(th.hover).text_color(th.text_strong))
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
                                        .rounded(px(7.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_none()
                                        .text_size(px(14.))
                                        .text_color(th.muted)
                                        .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                                        .cursor_pointer()
                                        .child(svg().path("kimi/more.svg").size(px(14.)).text_color(th.muted))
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
                    let menu_root = crate::packages::app_components::src::sidebar::WorkspaceDirectory::subtitle_path(key);
                    let ws_is_remote = crate::packages::app_components::src::sidebar::WorkspaceMenu::is_remote_target(
                        rows.first().map(|r| r.host_id.as_str()),
                    );
                    let mut menu_row = div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(24.))
                        .py(px(4.))
                        .when(ws_is_remote, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(th.accent_soft)
                                    .text_size(px(10.))
                                    .text_color(th.accent)
                                    .child("SSH"),
                            )
                        });
                    if !menu_ws.is_empty() {
                        let trust_ws = menu_ws.clone();
                        let trust_root = menu_root.clone();
                        menu_row = menu_row.child(
                            div()
                                .id("ws-menu-trust")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(6.))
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
                                .rounded(px(6.))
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
                                .rounded(px(6.))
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
                                .rounded(px(6.))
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
                            .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(th.accent))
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
                    let multi_checked = self.sidebar_multi && self.sidebar_selected.contains(&s.id);
                    let multi_toggle_id = s.id.clone();
                    let mut row_inner = div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_start()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .w(px(16.))
                                        .h(px(16.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(self.sidebar_multi, |d| {
                                            d.child(if multi_checked {
                                                svg().path("kimi/checkbox-checked.svg").size(px(14.)).text_color(th.accent).into_any_element()
                                            } else {
                                                div().w(px(13.)).h(px(13.)).rounded(px(4.)).border_1().border_color(th.line_strong).bg(th.bg).into_any_element()
                                            })
                                        }),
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
                                                .font_weight(if is_sel {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight(450.)
                                                })
                                                .text_color(if is_sel {
                                                    th.accent
                                                } else {
                                                    th.text
                                                })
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
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(px(6.))
                                    .border(px(1.))
                                    .border_color(wt_bd)
                                    .bg(wt_bg)
                                    .text_size(px(11.))
                                    .line_height(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(wt_fg)
                                    .child(
                                        crate::packages::app_components::src::worktree::SessionWorktreeIcon::session_worktree_icon_el(
                                            s.wt_invalid(),
                                            !s.host_id.is_empty(),
                                            th,
                                        )
                                        .text_size(px(10.))
                                        .text_color(wt_fg),
                                    )
                                    .child(t(self.locale(), wt_key)),
                            );
                        }
                        if s.pr_number > 0 {
                            let pr_key = crate::apps::desktop::src::renderer::components::chat::SessionInfoFolder::normalized_pr_state(&s.pr_state);
                            let pr_bd = match pr_key.as_str() {
                                "open" => th.success_bd,
                                "merged" => th.accent,
                                _ => th.line,
                            };
                            sub = sub.child(
                                crate::packages::app_components::src::worktree::SessionPullRequestState::session_pull_request_state_el(
                                    &pr_key,
                                    &format!("#{}", s.pr_number),
                                    th,
                                )
                                .flex_none()
                                .px(px(4.))
                                .border(px(1.))
                                .border_color(pr_bd)
                                .line_height(px(11.))
                                .font_weight(FontWeight::MEDIUM),
                            );
                        }
                        row_inner = row_inner.child(sub);
                    }
                    group_rows.push(
                        div()
                            .id(("session", row_ix))
                            .relative()
                            .mt(px(2.))
                            .px(px(9.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .when(is_sel, |d| {
                                d.bg(th.accent_soft)
                                    .border_l(px(2.))
                                    .border_color(th.accent)
                            })
                            .when(!is_sel, |d| d.hover(|d| d.bg(th.hover)))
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
                                                .rounded(px(7.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .flex_none()
                                                .text_size(px(14.))
                                                .text_color(if is_pinned { th.accent } else { th.muted })
                                                .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                                                .cursor_pointer()
                                                .child(svg().path(if is_pinned { "kimi/unpin-from-top.svg" } else { "kimi/pin-to-top.svg" }).size(px(13.)).text_color(if is_pinned { th.accent } else { th.muted }))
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
                                            .rounded(px(7.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_none()
                                            .text_size(px(14.))
                                            .text_color(th.muted)
                                            .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                                            .cursor_pointer()
                                            .child(svg().path(if self.side_tab == SideTab::Done { "kimi/undo.svg" } else { "kimi/archive.svg" }).size(px(13.)).text_color(th.muted))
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
                                    if this.sidebar_multi {
                                        if this.sidebar_selected.contains(&multi_toggle_id) {
                                            this.sidebar_selected.remove(&multi_toggle_id);
                                        } else {
                                            this.sidebar_selected.insert(multi_toggle_id.clone());
                                        }
                                        cx.notify();
                                    } else {
                                        this.open_session(id.clone(), cx);
                                    }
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
                                    .rounded(px(7.))
                                    .hover(|d| d.bg(th.hover).text_color(th.text))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(th.muted)
                                    .child(svg().path(if expanded_now { "kimi/chevron-up.svg" } else { "kimi/chevron-down.svg" }).size(px(12.)).text_color(th.muted))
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
        if !groups.is_empty() || !filtered.is_empty() {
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
                                    .child(svg().path(if section_collapsed { "kimi/chevron-right.svg" } else { "kimi/chevron-down.svg" }).size(px(12.)).text_color(th.faint)),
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
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(th.muted)
                            .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                            .cursor_pointer()
                            .child(svg().path(if all_collapsed { "kimi/chevron-down.svg" } else { "kimi/chevron-up.svg" }).size(px(13.)).text_color(th.muted))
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
                    .when(self.side_tab != SideTab::Projects, |header| header.child(
                        div()
                            .id("sidebar-multi-toggle")
                            .h(px(26.))
                            .px(px(6.))
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .flex_none()
                            .bg(if self.sidebar_multi { th.accent_soft } else { hsla(0.0, 0.0, 0.0, 0.0) })
                            .text_size(px(12.))
                            .text_color(if self.sidebar_multi { th.accent } else { th.muted })
                            .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                            .cursor_pointer()
                            .child(svg().path("kimi/checkbox-checked.svg").size(px(13.)).text_color(if self.sidebar_multi { th.accent } else { th.muted }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.sidebar_multi = !this.sidebar_multi;
                                    this.sidebar_delete_pending.clear();
                                    if !this.sidebar_multi {
                                        this.sidebar_selected.clear();
                                    }
                                    cx.notify();
                                }),
                            ),
                    ))
                    .child(
                        div()
                            .id("section-new-workspace")
                            .w(px(26.))
                            .h(px(26.))
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                            .cursor_pointer()
                            .child(svg().path("kimi/add.svg").size(px(14.)).text_color(th.muted))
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
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .hover(|d| d.bg(th.hover).text_color(th.text_strong))
                            .cursor_pointer()
                            .child(svg().path("kimi/sliders.svg").size(px(13.)).text_color(th.muted))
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
            if self.sidebar_multi {
                let all_visible_ids = visible_ids.clone();
                let sel_count = self.sidebar_selected.len();
                let is_all_sel = !all_visible_ids.is_empty()
                    && all_visible_ids.iter().all(|id| self.sidebar_selected.contains(id));
                let all_ids_c = all_visible_ids.clone();
                let done_tab = self.side_tab == SideTab::Done;
                scroll_rows.push(
                    div()
                        .id("sidebar-batch-bar")
                        .mx(px(6.))
                        .my(px(4.))
                        .p(px(8.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(th.line)
                        .bg(th.bg)
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .id("batch-select-all")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.accent)
                                        .cursor_pointer()
                                        .child(t(self.locale(), if is_all_sel { "admin.clearSelection" } else { "admin.selectAll" }))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                if is_all_sel {
                                                    this.sidebar_selected.clear();
                                                } else {
                                                    for id in &all_ids_c {
                                                        this.sidebar_selected.insert(id.clone());
                                                    }
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.muted)
                                        .child(t(self.locale(), "admin.batchSelected").replace("{n}", &sel_count.to_string())),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .id("batch-pin")
                                        .px(px(7.))
                                        .py(px(3.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(th.line)
                                        .cursor_pointer()
                                        .hover(|d| d.bg(th.hover))
                                        .text_size(px(11.))
                                        .text_color(th.text)
                                        .child(t(self.locale(), if sidebar_pin_updates(&self.sidebar_selected, &self.pinned).0 { "sidebar.pin" } else { "sidebar.unpin" }))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                let (_, ids) = sidebar_pin_updates(&this.sidebar_selected, &this.pinned);
                                                for id in ids {
                                                    this.toggle_pin(&id, cx);
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("batch-archive")
                                        .px(px(7.))
                                        .py(px(3.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(th.line)
                                        .cursor_pointer()
                                        .hover(|d| d.bg(th.hover))
                                        .text_size(px(11.))
                                        .text_color(th.text)
                                        .child(t(self.locale(), if done_tab { "sidebar.reopen" } else { "sidebar.archive" }))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                let ids: Vec<String> = this.sidebar_selected.drain().collect();
                                                for id in ids {
                                                    if done_tab {
                                                        let _ = this.cmd_tx.send(UiCmd::RestoreSession(id));
                                                    } else {
                                                        this.archive_session(id, cx);
                                                    }
                                                }
                                                this.sidebar_multi = false;
                                                cx.notify();
                                            }),
                                        ),
                                )
                                .child(div().id("batch-delete").px(px(7.)).py(px(3.)).rounded(px(6.))
                                    .text_size(px(11.)).text_color(th.danger).cursor_pointer()
                                    .child(t(self.locale(), "common.delete"))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.sidebar_delete_pending = this.sidebar_selected.iter().cloned().collect();
                                        this.sidebar_delete_pending.sort();
                                        cx.notify();
                                    })))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .id("batch-cancel")
                                        .px(px(7.))
                                        .py(px(3.))
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .hover(|d| d.bg(th.hover))
                                        .text_size(px(11.))
                                        .text_color(th.muted)
                                        .child(t(self.locale(), "common.cancel"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                this.sidebar_multi = false;
                                                this.sidebar_selected.clear();
                                                cx.notify();
                                            }),
                                        ),
                                ),
                        )
                        .into_any_element(),
                );
            }
        }
        if let Some(confirmation) = self.sidebar_delete_confirmation(th, cx) {
            scroll_rows.push(confirmation);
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

#[cfg(test)]
mod sidebar_selection_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn mixed_selection_pins_only_unpinned_sessions() {
        let selected = ["pinned".to_string(), "ordinary".to_string()].into_iter().collect();
        let (pin, changes) = sidebar_pin_updates(&selected, &["pinned".to_string()]);
        assert!(pin);
        assert_eq!(changes, vec!["ordinary"]);
    }

    #[core::prelude::v1::test]
    fn pinned_selection_unpins_every_selected_session_once() {
        let selected = ["second".to_string(), "first".to_string()].into_iter().collect();
        let (pin, changes) = sidebar_pin_updates(&selected, &["first".to_string(), "second".to_string()]);
        assert!(!pin);
        assert_eq!(changes, vec!["first", "second"]);
        assert!(sidebar_pin_updates(&std::collections::HashSet::new(), &[]).1.is_empty());
    }

    #[core::prelude::v1::test]
    fn sidebar_batch_action_labels_exist_in_both_locales() {
        for locale in [Locale::En, Locale::Zh] {
            for key in ["sidebar.pin", "sidebar.unpin", "sidebar.archive", "sidebar.reopen", "common.cancel", "sidebar.deleteConfirmMessage", "sidebar.deleteConfirmButton", "admin.selectAll", "admin.clearSelection", "admin.batchSelected"] {
                assert_ne!(t(locale, key), key);
            }
        }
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
                .h(px(29.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .when(active, |d| d.bg(th.bg).shadow_sm())
                .text_size(px(13.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { th.text_strong } else { th.muted })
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
                        if this.side_tab != tab {
                            this.sidebar_multi = false;
                            this.sidebar_selected.clear();
                            this.sidebar_delete_pending.clear();
                        }
                        this.side_tab = tab;
                        if tab == SideTab::Projects {
                            let _ = this.cmd_tx.send(UiCmd::SettingsFetch("workspaces".to_string()));
                        }
                        this.save_ui_state();
                        cx.notify();
                    }),
                )
    .into_any_element()
}