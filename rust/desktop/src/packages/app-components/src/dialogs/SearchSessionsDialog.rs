//! Desktop methods ported from dialogs/SearchSessionsDialog.rs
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
    pub fn search_overlay_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let search_overlay: AnyElement = {
            let items = self.search_items();
            let ws_count = items
                .iter()
                .filter(|i| matches!(i, SearchItem::Workspace { .. }))
                .count();
            let has_sessions = items
                .iter()
                .any(|i| matches!(i, SearchItem::Session(_)));
            let mut seen_ws = false;
            let mut seen_sessions = false;
            let mut list = div()
                .id("search-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_width(px(SCROLLBAR_W))
                .flex()
                .flex_col()
                .px(px(8.))
                .py(px(4.))
                .gap(px(2.));
            if items.is_empty() {
                let empty_text: &'static str =
                    if self.search_query.trim().is_empty() {
                        t(self.locale(), "sidebar.search_empty")
                    } else {
                        t(self.locale(), "sidebar.search_no_results")
                    };
                list = list.child(
                    div()
                        .w_full()
                        .py(px(32.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(th.muted)
                                .child(empty_text),
                        ),
                );
            }
            for (ix, item) in items.iter().enumerate() {
                if let SearchItem::Workspace { gkey, name } = item {
                    if has_sessions && !seen_ws {
                        seen_ws = true;
                        list = list.child(
                            div()
                                .w_full()
                                .px(px(12.))
                                .pt(px(8.))
                                .pb(px(2.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(format!(
                                            "{} {}",
                                            t(self.locale(), "search.workspaces"),
                                            ws_count
                                        )),
                                ),
                        );
                    }
                    let is_sel = ix == self.search_selected;
                    let item_clone = item.clone();
                    list = list.child(
                        div()
                            .id(("search-ws", ix))
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(is_sel, |d| d.bg(th.selected))
                            .hover(|d| d.bg(th.hover))
                            .child(
                                div()
                                    .flex_none()
                                    .truncate()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(th.text)
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(th.faint)
                                    .child(gkey.clone()),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.stop_propagation();
                                    this.activate_search_item(&item_clone, cx);
                                }),
                            ),
                    );
                    continue;
                }
                if ws_count > 0 && !seen_sessions {
                    seen_sessions = true;
                    list = list.child(
                        div()
                            .w_full()
                            .px(px(12.))
                            .pt(px(8.))
                            .pb(px(2.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(th.faint)
                                    .child(format!(
                                        "{} {}",
                                        t(self.locale(), "search.sessions"),
                                        items.len() - ws_count
                                    )),
                                ),
                        );
                }
                let SearchItem::Session(sid) = item else {
                    continue;
                };
                let Some(row) = self.sessions.iter().find(|s| &s.id == sid) else {
                    continue;
                };
                let is_sel = ix == self.search_selected;
                let item_clone = item.clone();
                let ws_name = if row.workspace_root.is_empty() {
                    path_basename(&row.cwd)
                } else {
                    path_basename(&row.workspace_root)
                };
                let snippet = truncate(&row.last_prompt, 40);
                list = list.child(
                    div()
                        .id(("search-hit", ix))
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(is_sel, |d| d.bg(th.selected))
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(14.))
                                        .line_height(px(20.))
                                        .text_color(th.text)
                                        .child(row.title.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(fmt_relative(&row.updated_at, self.locale())),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(th.muted)
                                .child(format!("{ws_name} · {snippet}")),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                cx.stop_propagation();
                                this.activate_search_item(&item_clone, cx);
                            }),
                        ),
                );
            }
            div()
                .id("search-overlay")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(th.scrim)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(560.))
                        .max_w(relative(0.92))
                        .max_h(relative(0.72))
                        .rounded(px(18.))
                        .bg(th.bg)
                        .border(px(1.))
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
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_this, _ev, _w, cx| {
                                cx.stop_propagation();
                            }),
                        )
                        .child(
                            div()
                                .px(px(22.))
                                .pt(px(16.))
                                .pb(px(4.))
                                .child(
                                    div()
                                        .rounded(px(8.))
                                        .border(px(1.))
                                        .border_color(th.line_strong)
                                        .px(px(8.))
                                        .py(px(6.))
                                        .child(
                                            Textarea::new(&self.search_input)
                                                .appearance(false)
                                                .bordered(false)
                                                .w_full(),
                                        ),
                                ),
                        )
                        .child(list)
                        .child(
                            div()
                                .px(px(16.))
                                .py(px(8.))
                                .border_t(px(1.))
                                .border_color(th.line)
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(t(self.locale(), "sidebar.search_hint")),
                                ),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.search_open = false;
                        cx.notify();
                    }),
                )
                .into_any_element()
        };
        search_overlay
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchSessionsDialogState {
    pub query: String,
    pub selected_index: usize,
    pub open: bool,
    pub focused: bool,
}

pub fn clamp_index(len: usize, i: isize) -> usize {
    if len == 0 {
        return 0;
    }
    i.max(0).min((len - 1) as isize) as usize
}

pub fn scroll_selected_into_view(selected_index: usize, len: usize) -> Option<usize> {
    (len > 0).then_some(clamp_index(len, selected_index as isize))
}

pub fn r#move(state: &mut SearchSessionsDialogState, len: usize, delta: isize) -> usize {
    state.selected_index = clamp_index(len, state.selected_index as isize + delta);
    state.selected_index
}

pub fn open_hit(state: &mut SearchSessionsDialogState, id: &str) -> String {
    state.open = false;
    id.to_string()
}

pub fn open_workspace_hit(state: &mut SearchSessionsDialogState, id: &str) -> String {
    state.open = false;
    id.to_string()
}

pub fn clear_query(state: &mut SearchSessionsDialogState) {
    state.query.clear();
    state.selected_index = 0;
    state.focused = true;
}

pub fn open_selected<T: Clone>(state: &mut SearchSessionsDialogState, items: &[T]) -> Option<T> {
    let item = items.get(state.selected_index).cloned()?;
    state.open = false;
    Some(item)
}

pub fn focus_input(state: &mut SearchSessionsDialogState) {
    state.focused = true;
}

pub fn on_keydown(
    state: &mut SearchSessionsDialogState,
    len: usize,
    key: &str,
    is_ime: bool,
) -> Option<&'static str> {
    if is_ime {
        return (key == "Escape").then_some("stop-propagation");
    }
    match key {
        "ArrowDown" => {
            r#move(state, len, 1);
            Some("move")
        }
        "ArrowUp" => {
            r#move(state, len, -1);
            Some("move")
        }
        "Enter" => Some("open-selected"),
        _ => None,
    }
}
