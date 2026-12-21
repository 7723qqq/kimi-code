//! Desktop methods ported from chat/ConversationToc.rs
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
    pub fn toc_el(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let toc_items: Vec<(usize, String)> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind == 0)
            .map(|(ix, l)| (ix, toc_title_for_line(l)))
            .collect();
        let toc_el: AnyElement = if toc_items.len() > 2 {
            let active_line = self
                .toc_active_line
                .filter(|ix| toc_items.iter().any(|(l, _)| l == ix))
                .or_else(|| toc_items.last().map(|(l, _)| *l));
            let wave: Option<f32> = self
                .toc_hover_ix
                .filter(|h| *h < toc_items.len())
                .map(|h| h as f32);
            let mut rail_col = div()
                .flex()
                .flex_col()
                .max_h(px(240.))
                .overflow_hidden()
                .py(px(8.));
            for (i, (line_ix, _title)) in toc_items.iter().enumerate() {
                let target = *line_ix;
                let is_active = active_line == Some(target);
                let is_hover = self.toc_hover_ix == Some(i);
                let scale: f32 = match wave {
                    Some(w) => {
                        let prox = (1.0 - (i as f32 - w).abs() / 3.0).max(0.0);
                        1.0 + 2.5 * prox.powf(1.5)
                    }
                    None => 1.0,
                };
                let bar_bg = if is_active || is_hover {
                    th.accent
                } else if self.toc_open {
                    th.muted
                } else {
                    th.line_strong
                };
                rail_col = rail_col.child(
                    div()
                        .id(("toc-bar", i))
                        .h(px(8.))
                        .w(px(44.))
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .cursor_pointer()
                        .child(
                            div()
                                .h(px(2.))
                                .w(px(8.0 * scale))
                                .rounded_full()
                                .bg(bar_bg),
                        )
                        .on_mouse_move(cx.listener(move |this, _ev, _w, cx| {
                            if this.toc_hover_ix != Some(i) || !this.toc_open {
                                this.toc_hover_ix = Some(i);
                                this.toc_open = true;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.toc_active_line = Some(target);
                                this.scroll_to_transcript_line(target, cx);
                                cx.notify();
                            }),
                        ),
                );
            }
            let mut toc_wrap = div()
                .id("conversation-toc")
                .absolute()
                .left(px(12.))
                .top(px(0.))
                .bottom(px(0.))
                .w(px(44.))
                .flex()
                .flex_col()
                .justify_center()
                .child(rail_col);
            if self.toc_open {
                let mut dir_list = div().flex().flex_col();
                for (i, (line_ix, title)) in toc_items.iter().enumerate() {
                    let target = *line_ix;
                    let is_active = active_line == Some(target);
                    let is_hover = self.toc_hover_ix == Some(i);
                    dir_list = dir_list.child(
                        div()
                            .id(("toc-entry", i))
                            .h(px(36.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(is_active || is_hover, |d| d.bg(th.hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(th.text)
                                    .child(title.clone()),
                            )
                            .on_mouse_move(cx.listener(move |this, _ev, _w, cx| {
                                if this.toc_hover_ix != Some(i) {
                                    this.toc_hover_ix = Some(i);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.toc_active_line = Some(target);
                                    this.scroll_to_transcript_line(target, cx);
                                    cx.notify();
                                }),
                            ),
                    );
                }
                let locale = self.locale();
                let dir_card = div()
                    .id("toc-directory")
                    .flex()
                    .flex_col()
                    .w(px(260.))
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .track_scroll(&self.toc_scroll)
                    .rounded(px(12.))
                    .border(px(0.5))
                    .border_color(th.line_strong)
                    .bg(th.raised)
                    .shadow_sm()
                    .py(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px(px(12.))
                            .py(px(4.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .child(t(locale, "conversation.toc")),
                            )
                            .child(
                                div()
                                    .id("toc-close")
                                    .px(px(6.))
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .text_color(th.muted)
                                    .hover(|d| d.text_color(th.text))
                                    .child("×")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.toc_open = false;
                                            this.toc_hover_ix = None;
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .child(dir_list);
                toc_wrap = toc_wrap.child(
                    div()
                        .absolute()
                        .left(px(44.))
                        .top(px(0.))
                        .bottom(px(0.))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(dir_card),
                );
            }
            toc_wrap.into_any_element()
        } else {
            div().into_any_element()
        };
        toc_el
    }
}
