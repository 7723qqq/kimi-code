//! Desktop methods ported from renderer/components/mobile/MobileSwitcherSheet.rs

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
        let mut panel = div()
            .relative()
            .when(drag_top > 0.0, |d| d.top(px(drag_top)))
            .flex()
            .flex_col()
            .w_full()
            .max_h(relative(0.86))
            .rounded(px(16.))
            .bg(th.raised)
            .border(px(0.5))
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
            .rounded(px(10.))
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
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(if cur { th.accent } else { th.text })
                                    .child(row.title.clone()),
                            )
                            .when(row.busy, |d| {
                                d.child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(th.accent)
                                        .flex_none(),
                                )
                            }),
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
                .rounded(px(10.))
                .bg(th.raised)
                .border(px(0.5))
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
                .rounded(px(10.))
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
        body = body.child(seg);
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
            for (ix, s) in rows.iter().enumerate() {
                let sub = {
                    let root = if s.workspace_root.is_empty() {
                        s.cwd.clone()
                    } else {
                        s.workspace_root.clone()
                    };
                    path_basename(&root)
                };
                body = body.child(self.mobile_session_row(th, s, ix, Some(sub), cx));
            }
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
            }
            let mut ix = 0usize;
            for (root, label, grows) in groups {
                let collapsed = self.mobile_collapsed.contains(&root);
                let root_c = root.clone();
                let mut head = div()
                    .id(("mobile-group-head", ix))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(44.))
                    .mx(px(8.))
                    .px(px(12.))
                    .rounded(px(10.))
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
                let mut visible: Vec<SessionRow> = grows.iter().take(limit).cloned().collect();
                if !expanded && !selected_id.is_empty() && !visible.iter().any(|s| s.id == selected_id) {
                    if let Some(active_row) = grows.iter().find(|s| s.id == selected_id) {
                        visible.push(active_row.clone());
                    }
                }
                for s in visible.iter() {
                    body = body.child(self.mobile_session_row(th, s, ix, None, cx));
                    ix += 1;
                }
                if grows.len() > GROUP_INITIAL_COUNT {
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
                            .rounded(px(10.))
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
        self.sheet_shell(th, String::new(), body.into_any_element(), cx)
    }
}
