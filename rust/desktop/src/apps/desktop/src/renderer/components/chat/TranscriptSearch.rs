//! Desktop methods ported from renderer/components/chat/TranscriptSearch.rs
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
    pub fn find_bar_el(&self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let find_lines_now = self.find_matched_lines();
        let find_total: usize = if self.find_query.is_empty() {
            0
        } else {
            self.lines
                .iter()
                .map(|l| l.text.matches(&self.find_query).count())
                .sum()
        };
        let find_ordinal: usize = match self.find_pos {
            Some(pos) => {
                let before: usize = find_lines_now
                    .iter()
                    .take(pos)
                    .map(|ix| self.lines[*ix].text.matches(&self.find_query).count())
                    .sum();
                before + 1
            }
            None => 1,
        };
        let find_count_label = if self.find_query.is_empty() {
            String::new()
        } else if find_total == 0 {
            "无结果".to_string()
        } else {
            tr_fmt_named(self.locale(), "{find_ordinal}/{find_total} 条结果", &[("find_ordinal", (find_ordinal).to_string()), ("find_total", (find_total).to_string())])
        };
        let find_bar: AnyElement = div()
            .id("find-bar")
            .absolute()
            .top(px(PANEL_HEAD_H + 12.))
            .right(px(12.))
            .w(px(340.))
            .max_w(relative(0.92))
            .rounded(px(20.))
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
            .items_center()
            .gap_2()
            .px(px(8.))
            .py(px(4.))
            .child(
                div()
                    .ml(px(4.))
                    .flex_none()
                    .text_size(px(14.))
                    .text_color(th.muted)
                    .child("⌕"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        Textarea::new(&self.find_input)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    ),
            )
            .when(!find_count_label.is_empty(), |bar| {
                bar.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(th.faint)
                        .child(find_count_label.clone()),
                )
                .child(div().w(px(0.5)).h(px(16.)).flex_none().bg(th.line))
            })
            .child(
                div()
                    .id("find-prev")
                    .w(px(26.))
                    .h(px(26.))
                    .rounded_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .child("∧")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.find_advance(false, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("find-next")
                    .w(px(26.))
                    .h(px(26.))
                    .rounded_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .child("∨")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.find_advance(true, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .id("find-close")
                    .w(px(26.))
                    .h(px(26.))
                    .rounded_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .hover(|d| d.bg(th.hover))
                    .cursor_pointer()
                    .child("✕")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            this.find_open = false;
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element();
        find_bar
    }
}
