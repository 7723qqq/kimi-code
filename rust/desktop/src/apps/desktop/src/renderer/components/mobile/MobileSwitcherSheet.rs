//! Desktop methods ported from renderer/components/mobile/MobileSwitcherSheet.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::{HashMap, HashSet};
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn mobile_close_sheets(&mut self) {
        self.show_mobile_switcher = false;
        self.show_mobile_settings = false;
        self.mobile_settings_view = "main".to_string();
        self.mobile_menu_for = None;
        self.sheet_drag = None;
        self.sheet_drag_offset = 0.0;
        self.fonts_target = None;
    }

    pub fn sheet_shell(
        &mut self,
        th: Theme,
        title: String,
        body: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drag_top = self.sheet_drag_offset;
        let mut panel = crate::packages::app_components::src::dialogs::BottomSheet::bottom_sheet_el(
            &title,
            div().into_any_element(),
            th,
        )
            .relative()
            .when(drag_top > 0.0, |d| d.top(px(drag_top)))
            .flex()
            .flex_col()
            .w_full()
            .max_h(relative(crate::packages::app_components::src::dialogs::BottomSheet::DEFAULT_MAX_HEIGHT_RATIO as f32))
            .rounded(px(12.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(th.line)
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.25),
                offset: point(px(0.0), px(-8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(
                div()
                    .id("sheet-grab")
                    .flex_none()
                    .flex()
                    .justify_center()
                    .pt(px(10.))
                    .pb(px(6.))
                    .cursor(CursorStyle::OpenHand)
                    .child(
                        div()
                            .w(px(38.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(th.line_strong),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                            let y = f32::from(ev.position.y);
                            this.sheet_drag = Some((y, y, std::time::Instant::now(), 0.0));
                            this.sheet_drag_offset = 0.0;
                            cx.notify();
                        }),
                    ),
            );
        if !title.is_empty() {
            panel = panel.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(16.))
                    .pt(px(6.))
                    .pb(px(10.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.text)
                            .child(title),
                    ),
            );
        }
        panel = panel.child(
            div()
                .id("sheet-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .pb(px(16.))
                .child(body),
        );
        div()
            .id("bottom-sheet")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .justify_end()
            .child(
                div()
                    .id("bottom-sheet-scrim")
                    .absolute()
                    .inset_0()
                    .bg(hsla(0.0, 0.0, 0.0, 0.35))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.mobile_close_sheets();
                            cx.notify();
                        }),
                    ),
            )
            .child(panel)
            .into_any_element()
    }

    pub fn mobile_session_row(
        &mut self,
        th: Theme,
        row: &SessionRow,
        ix: usize,
        sub_ws: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id.clone();
        let cur = self.selected.as_deref() == Some(id.as_str());
        let time_label = if !row.activity.is_empty() {
            row.activity.clone()
        } else {
            row.updated_at.chars().take(16).collect()
        };
        let is_unread = self.unread.get(&id).copied().unwrap_or(false) && !row.busy;
        let badge = crate::apps::desktop::src::renderer::components::mobile::mobile_session_row::row_badge_kind(
            None,
            0,
            row.busy,
            is_unread,
        );
        let menu_open = self.mobile_menu_for.as_deref() == Some(id.as_str());
        let row_id = id.clone();
        let mut el = div()
            .id(("mobile-session", ix))
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(44.))
            .mx(px(8.))
            .px(px(12.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(cur, |d| d.bg(th.accent_soft))
            .hover(|d| d.bg(th.hover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        crate::apps::desktop::src::renderer::components::mobile::mobile_session_row::mobile_session_row_el(
                            &row.title,
                            cur,
                            badge,
                            th,
                        )
                        .bg(rgba(0))
                        .px(px(0.))
                        .py(px(0.))
                        .rounded(px(0.))
                        .text_color(if cur { th.accent } else { th.text }),
                    )
                    .when(sub_ws.is_some(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(th.faint)
                                .child(sub_ws.clone().unwrap_or_default()),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(th.faint)
                    .child(time_label),
            )
            .child(
                div()
                    .id(("mobile-session-menu-btn", ix))
                    .w(px(36.))
                    .h(px(36.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .text_size(px(15.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .child("⋯")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            if this.mobile_menu_for.as_deref() == Some(id.as_str()) {
                                this.mobile_menu_for = None;
                            } else {
                                this.mobile_menu_for = Some(id.clone());
                            }
                            cx.notify();
                        }),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    this.open_session(row_id.clone(), cx);
                    this.mobile_close_sheets();
                    cx.notify();
                }),
            );
        if menu_open {
            let rid = row.id.clone();
            let mut menu = div()
                .id(("mobile-session-menu", ix))
                .absolute()
                .right(px(12.))
                .top(px(44.))
                .w(px(150.))
                .rounded(px(12.))
                .bg(th.bg)
                .border(px(1.))
                .border_color(th.line)
                .shadow(vec![BoxShadow {
                    color: hsla(0.0, 0.0, 0.0, 0.18),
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
            let rename_id = rid.clone();
            menu = menu.child(
                div()
                    .id(("mobile-menu-rename", ix))
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(self.tr_text("重命名"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            this.open_session(rename_id.clone(), cx);
                            this.renaming = true;
                            this.mobile_close_sheets();
                            cx.notify();
                        }),
                    ),
            );
            let archive_id = rid.clone();
            menu = menu.child(
                div()
                    .id(("mobile-menu-archive", ix))
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .text_color(th.text)
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(self.tr_text("归档"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            let _ = this.cmd_tx.send(UiCmd::ArchiveSession(archive_id.clone()));
                            this.mobile_menu_for = None;
                            cx.notify();
                        }),
                    ),
            );
            let delete_id = rid.clone();
            menu = menu.child(
                div()
                    .id(("mobile-menu-delete", ix))
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .text_color(th.danger)
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(self.tr_text("删除"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            cx.stop_propagation();
                            this.pending_delete_id = Some(delete_id.clone());
                            this.mobile_close_sheets();
                            cx.notify();
                        }),
                    ),
            );
            el = el.child(menu);
        }
        el.into_any_element()
    }

    pub fn mobile_switcher_sheet_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale();
        let mut body = div().flex().flex_col();
        body = body.child(
            div()
                .id("mobile-new-chat")
                .flex()
                .items_center()
                .gap(px(10.))
                .min_h(px(44.))
                .mx(px(8.))
                .px(px(12.))
                .rounded(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.accent)
                .cursor_pointer()
                .hover(|d| d.bg(th.hover))
                .child("✎")
                .child(t(locale, "hdr.new_session"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        let _ = this.cmd_tx.send(UiCmd::NewSession(
                            this.swarm_on,
                            this.tower_on,
                            this.new_session_worktree_request(),
                        ));
                        this.status = "创建会话…".into();
                        this.mobile_close_sheets();
                        cx.notify();
                    }),
                ),
        );
        let flat = self.mobile_switcher_flat;
        let mut seg = div().flex().gap(px(4.)).mx(px(12.)).mt(px(4.)).mb(px(8.)).flex_none();
        for (value, key) in [
            (false, "sidebar.view_flat"),
            (true, "sidebar.view_grouped"),
        ] {
            let active = flat == !value;
            let lbl = t(locale, key).to_string();
            seg = seg.child(
                div()
                    .id(if active { "mobile-view-active" } else { "mobile-view-idle" })
                    .flex_1()
                    .h(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                    .when(!active, |d| d.text_color(th.muted))
                    .child(lbl)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.mobile_switcher_flat = !value;
                            cx.notify();
                        }),
                    ),
            );
        }
        body = body.child(
            crate::packages::app_ui::src::components::ui::SegmentedControl::Props {
                modelValue: if flat { "flat" } else { "grouped" }.to_string(),
                options: json!([]),
                size: "sm".to_string(),
                disabled: false,
            }
            .segmented_control_el(seg),
        );
        let sessions = self.sessions.clone();
        let selected_id = self.selected.clone().unwrap_or_default();
        if flat {
            let mut rows: Vec<SessionRow> =
                sessions.iter().filter(|s| !s.archived).cloned().collect();
            rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            if rows.is_empty() {
            body = body.child(
                div().px(px(16.)).py(px(24.)).text_size(px(13.)).text_color(th.faint).child(t(locale, "mobile.emptySessions")),
            );
            }
            let mut rows_els: Vec<AnyElement> = Vec::new();
            for (ix, s) in rows.iter().enumerate() {
                let sub = {
                    let root = if s.workspace_root.is_empty() {
                        s.cwd.clone()
                    } else {
                        s.workspace_root.clone()
                    };
                    path_basename(&root)
                };
                rows_els.push(self.mobile_session_row(th, s, ix, Some(sub), cx));
            }
            body = body.child(
                crate::apps::desktop::src::renderer::components::mobile::mobile_session_list_view::mobile_session_list_view_el(
                    rows_els,
                    th,
                ),
            );
        } else {
            let mut groups: Vec<(String, String, Vec<SessionRow>)> = Vec::new();
            for s in sessions.iter().filter(|s| !s.archived) {
                let root = if s.workspace_root.is_empty() {
                    s.cwd.clone()
                } else {
                    s.workspace_root.clone()
                };
                match groups.iter_mut().find(|(r, _, _)| *r == root) {
                    Some(g) => g.2.push(s.clone()),
                    None => groups.push((root.clone(), path_basename(&root), vec![s.clone()])),
                }
            }
            groups.sort_by(|a, b| {
                let ma = a.2.iter().map(|s| s.updated_at.as_str()).max();
                let mb = b.2.iter().map(|s| s.updated_at.as_str()).max();
                mb.cmp(&ma)
            });
            if groups.is_empty() {
                body = body.child(
                    div().px(px(16.)).py(px(24.)).text_size(px(13.)).text_color(th.faint).child(t(locale, "mobile.emptyWs")),
                );
            } else {
                let project_names: Vec<String> = groups.iter().map(|(_, lbl, _)| lbl.clone()).collect();
                body = body.child(
                    crate::apps::desktop::src::renderer::components::mobile::mobile_projects_view::mobile_projects_view_el(
                        &project_names,
                        th,
                    ),
                );
            }
            let mut ix = 0usize;
            for (root, label, grows) in groups {
                let collapsed = crate::apps::desktop::src::renderer::components::mobile::mobile_session_list_view::is_group_collapsed(
                    self.mobile_collapsed.contains(&root),
                    "",
                );
                let root_c = root.clone();
                let mut head = div()
                    .id(("mobile-group-head", ix))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(44.))
                    .mx(px(8.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(div().text_size(px(13.)).text_color(th.muted).child(if collapsed { "▸" } else { "▾" }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.muted)
                            .child(label.clone()),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_size(px(11.)).text_color(th.faint).child(root.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if this.mobile_collapsed.contains(&root_c) {
                                this.mobile_collapsed.remove(&root_c);
                            } else {
                                this.mobile_collapsed.insert(root_c.clone());
                            }
                            this.mobile_menu_for = None;
                            cx.notify();
                        }),
                    );
                head = head.child(div().flex_none().text_size(px(11.)).text_color(th.faint).child(grows.len().to_string()));
                body = body.child(head);
                ix += 1;
                if collapsed {
                    continue;
                }
                let expanded = self.mobile_expanded_groups.contains(&root);
                let limit = if expanded {
                    grows.len()
                } else {
                    GROUP_INITIAL_COUNT + usize::from(grows.len() > GROUP_INITIAL_COUNT)
                };
                let grow_vals: Vec<Value> = grows
                    .iter()
                    .map(|s| json!({ "id": s.id }))
                    .collect();
                let visible_ids: Vec<String> =
                    crate::apps::desktop::src::renderer::components::mobile::mobile_session_group::visible_items(
                        &grow_vals,
                        limit,
                        if expanded { "" } else { selected_id.as_str() },
                    )
                    .into_iter()
                    .filter_map(|v| v.get("id").and_then(Value::as_str).map(String::from))
                    .collect();
                let visible: Vec<SessionRow> = visible_ids
                    .iter()
                    .filter_map(|id| grows.iter().find(|s| s.id == *id).cloned())
                    .collect();
                let mut group_row_els: Vec<AnyElement> = Vec::new();
                for s in visible.iter() {
                    group_row_els.push(self.mobile_session_row(th, s, ix, None, cx));
                    ix += 1;
                }
                body = body.child(
                    crate::apps::desktop::src::renderer::components::mobile::mobile_session_group::mobile_session_group_el(
                        &label,
                        group_row_els,
                        false,
                        th,
                    ),
                );
                if crate::apps::desktop::src::renderer::components::mobile::mobile_session_group::can_expand(
                    grows.len(),
                    GROUP_INITIAL_COUNT,
                    false,
                    false,
                ) {
                    let root_c2 = root.clone();
                    let lbl = if expanded {
                        t(locale, "mobile.showLess").to_string()
                    } else {
                        t(locale, "mobile.showMore").to_string()
                    };
                    body = body.child(
                        div()
                            .id(("mobile-group-more", ix))
                            .mx(px(8.))
                            .px(px(12.))
                            .h(px(40.))
                            .flex()
                            .items_center()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .cursor_pointer()
                            .hover(|d| d.bg(th.hover))
                            .rounded(px(8.))
                            .child(lbl)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    if this.mobile_expanded_groups.contains(&root_c2) {
                                        this.mobile_expanded_groups.remove(&root_c2);
                                    } else {
                                        this.mobile_expanded_groups.insert(root_c2.clone());
                                    }
                                    cx.notify();
                                }),
                            ),
                    );
                    ix += 1;
                }
            }
        }
        let model_rows: Vec<AnyElement> = self
            .models
            .iter()
            .take(8)
            .map(|m| {
                div()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(m.label.clone())
                    .into_any_element()
            })
            .collect();
        if !model_rows.is_empty() {
            body = body.child(
                crate::packages::app_components::src::composer::ModelSelectSheet::model_select_sheet_el(
                    &t(locale, "status.statusModel"),
                    model_rows,
                    th,
                ),
            );
        }
        let active_title = self
            .selected
            .as_ref()
            .and_then(|id| self.sessions.iter().find(|s| &s.id == id))
            .map(|s| s.title.clone())
            .unwrap_or_else(|| t(locale, "mobile.tabSessions").to_string());
        let header_el = crate::apps::desktop::src::renderer::components::mobile::mobile_chat_header::mobile_chat_header_el(
            &crate::apps::desktop::src::renderer::components::mobile::mobile_chat_header::Props {
                title: active_title,
                subtitle: String::new(),
                permission: String::new(),
                showBack: true,
                canManageSession: self.selected.is_some(),
                pinned: false,
            },
            th,
        )
        .into_any_element();
        let tab_bar_el = crate::apps::desktop::src::renderer::components::mobile::mobile_tab_bar::mobile_tab_bar_el(
            if flat { "sessions" } else { "projects" },
            locale,
            th,
        )
        .into_any_element();
        let shell_body = crate::apps::desktop::src::renderer::components::mobile::mobile_app_shell::mobile_app_shell_el(
            header_el,
            body.into_any_element(),
            tab_bar_el,
            th,
        )
        .into_any_element();
        self.sheet_shell(th, String::new(), shell_body, cx)
    }
}

pub const MOBILE_SWITCHER_EXPAND_BATCH: usize = 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MobileSwitcherSessionItem {
    pub id: String,
    pub title: String,
    pub updated_at_ms: i64,
    pub busy: bool,
    pub last_turn_reason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MobileSwitcherWorkspaceGroup {
    pub workspace_id: String,
    pub workspace_name: String,
    pub workspace_root: String,
    pub initial_count: usize,
    pub has_more: bool,
    pub loading_more: bool,
    pub sessions: Vec<MobileSwitcherSessionItem>,
}

pub trait MobileSwitcherSheetHost {
    fn emit_open(&mut self, _open: bool) {}
    fn emit_select(&mut self, _session_id: &str, _source: &str) {}
    fn emit_create(&mut self) {}
    fn emit_create_in_workspace(&mut self, _workspace_id: &str) {}
    fn emit_add_workspace(&mut self) {}
    fn emit_rename(&mut self, _id: &str, _title: &str) {}
    fn emit_archive(&mut self, _id: &str) {}
    fn emit_delete(&mut self, _id: &str) {}
    fn emit_delete_workspace(&mut self, _workspace_id: &str) {}
    fn emit_load_more(&mut self, _workspace_id: &str) {}
    fn copy_text(&mut self, _text: &str) -> bool {
        true
    }
    fn prompt_rename(&mut self, _current_title: &str) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopMobileSwitcherSheetHost {
    pub open: bool,
    pub selected: Option<(String, String)>,
    pub last_copied: Option<String>,
}

impl MobileSwitcherSheetHost for DesktopMobileSwitcherSheetHost {
    fn emit_open(&mut self, open: bool) {
        self.open = open;
    }
    fn emit_select(&mut self, session_id: &str, source: &str) {
        self.selected = Some((session_id.to_string(), source.to_string()));
    }
    fn copy_text(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
}

#[derive(Clone, Debug, Default)]
pub struct MobileSwitcherSheetController {
    pub groups: Vec<MobileSwitcherWorkspaceGroup>,
    pub active_id: String,
    pub attention_by_workspace: HashMap<String, usize>,
    pub collapsed_ids: HashSet<String>,
    pub visible_limits: HashMap<String, usize>,
    pub menu_for: Option<String>,
    pub ws_menu_for: Option<String>,
}

impl MobileSwitcherSheetController {
    pub fn new(groups: Vec<MobileSwitcherWorkspaceGroup>, active_id: String) -> Self {
        Self {
            groups,
            active_id,
            attention_by_workspace: HashMap::new(),
            collapsed_ids: HashSet::new(),
            visible_limits: HashMap::new(),
            menu_for: None,
            ws_menu_for: None,
        }
    }

    pub fn close(&self, host: &mut dyn MobileSwitcherSheetHost) {
        host.emit_open(false);
    }

    pub fn on_select_session(&self, host: &mut dyn MobileSwitcherSheetHost, id: &str) {
        host.emit_select(id, "sidebar");
        self.close(host);
    }

    pub fn on_create_in_workspace(&self, host: &mut dyn MobileSwitcherSheetHost, id: &str) {
        host.emit_create_in_workspace(id);
        self.close(host);
    }

    pub fn on_create(&self, host: &mut dyn MobileSwitcherSheetHost) {
        host.emit_create();
        self.close(host);
    }

    pub fn on_add_workspace(&self, host: &mut dyn MobileSwitcherSheetHost) {
        host.emit_add_workspace();
        self.close(host);
    }

    pub fn is_collapsed(&self, id: &str) -> bool {
        self.collapsed_ids.contains(id)
    }

    pub fn toggle_collapse(&mut self, id: &str) {
        if !self.collapsed_ids.remove(id) {
            self.collapsed_ids.insert(id.to_string());
        }
        self.menu_for = None;
        self.ws_menu_for = None;
    }

    pub fn display_limit_for(&self, group: &MobileSwitcherWorkspaceGroup) -> usize {
        self.visible_limits
            .get(&group.workspace_id)
            .copied()
            .unwrap_or(group.initial_count)
    }

    pub fn visible_sessions(&self, group: &MobileSwitcherWorkspaceGroup) -> Vec<MobileSwitcherSessionItem> {
        let limit = self.display_limit_for(group);
        let mut head: Vec<MobileSwitcherSessionItem> = group.sessions.iter().take(limit).cloned().collect();
        if !self.active_id.is_empty() && !head.iter().any(|s| s.id == self.active_id) {
            if let Some(active) = group.sessions.iter().find(|s| s.id == self.active_id) {
                head.push(active.clone());
            }
        }
        head
    }

    pub fn can_expand(&self, group: &MobileSwitcherWorkspaceGroup) -> bool {
        group.sessions.len() > self.display_limit_for(group) || group.has_more || group.loading_more
    }

    pub fn can_collapse(&self, group: &MobileSwitcherWorkspaceGroup) -> bool {
        self.display_limit_for(group) > group.initial_count
    }

    pub fn on_expand(&mut self, host: &mut dyn MobileSwitcherSheetHost, id: &str) {
        let Some(group) = self.groups.iter().find(|g| g.workspace_id == id).cloned() else {
            return;
        };
        let next = self.display_limit_for(&group) + MOBILE_SWITCHER_EXPAND_BATCH;
        self.visible_limits.insert(id.to_string(), next);
        if group.sessions.len() < next && group.has_more {
            host.emit_load_more(id);
        }
    }

    pub fn on_collapse(&mut self, id: &str) {
        self.visible_limits.remove(id);
    }

    pub fn ws_attention(&self, id: &str) -> usize {
        self.attention_by_workspace.get(id).copied().unwrap_or(0)
    }

    pub fn toggle_menu(&mut self, id: &str) {
        self.menu_for = if self.menu_for.as_deref() == Some(id) {
            None
        } else {
            Some(id.to_string())
        };
        self.ws_menu_for = None;
    }

    pub fn on_rename(&mut self, host: &mut dyn MobileSwitcherSheetHost, session: &MobileSwitcherSessionItem) {
        self.menu_for = None;
        if let Some(next) = host.prompt_rename(&session.title) {
            let trimmed = next.trim();
            if !trimmed.is_empty() {
                host.emit_rename(&session.id, trimmed);
            }
        }
    }

    pub fn on_archive(&mut self, host: &mut dyn MobileSwitcherSheetHost, id: &str) {
        self.menu_for = None;
        host.emit_archive(id);
    }

    pub fn on_delete(&mut self, host: &mut dyn MobileSwitcherSheetHost, id: &str) {
        self.menu_for = None;
        host.emit_delete(id);
    }

    pub fn toggle_ws_menu(&mut self, id: &str) {
        self.ws_menu_for = if self.ws_menu_for.as_deref() == Some(id) {
            None
        } else {
            Some(id.to_string())
        };
        self.menu_for = None;
    }

    pub fn on_copy_ws_path(&mut self, host: &mut dyn MobileSwitcherSheetHost, root: &str) {
        let _ = host.copy_text(root);
        self.ws_menu_for = None;
    }

    pub fn on_delete_workspace(&mut self, host: &mut dyn MobileSwitcherSheetHost, workspace_id: &str) {
        self.ws_menu_for = None;
        host.emit_delete_workspace(workspace_id);
    }
}
