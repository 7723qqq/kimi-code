//! Desktop methods ported from dialogs/HelpDialog.rs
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
    pub fn help_overlay_el(&mut self, th: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let help_overlay: AnyElement = {
            if self.help_reset_pending {
                self.help_reset_pending = false;
                self.help_query.clear();
                let empty = String::new();
                let help_input = self.help_input.clone();
                help_input.update(cx, |state, cx| {
                    state.set_value(&empty, window, cx);
                    state.focus(window, cx);
                });
            }
            let locale = self.locale();
            let q = self.help_query.trim().to_lowercase();
            let mut list = div()
                .id("help-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_width(px(SCROLLBAR_W))
                .flex()
                .flex_col()
                .px(px(8.))
                .py(px(4.))
                .gap(px(2.));
            let mut row_ix = 0usize;
            for (cmd, desc, _accepts, _no_args, arg_hint) in SLASH_DEFS {
                let desc_text = t(locale, desc).to_string();
                if !q.is_empty()
                    && !cmd.to_lowercase().contains(&q)
                    && !desc_text.to_lowercase().contains(&q)
                {
                    continue;
                }
                let cmd_owned = cmd.to_string();
                let has_hint = arg_hint.is_some();
                list = list.child(
                    div()
                        .id(("help-cmd", row_ix))
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.text)
                                .child(cmd_owned.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .justify_end()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(desc_text),
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.help_open = false;
                                if has_hint {
                                    this.input_refill_pending =
                                        Some(format!("{cmd_owned} "));
                                } else if this.execute_slash(&cmd_owned, cx) {
                                    this.clear_input_pending = true;
                                    this.has_input_text = false;
                                }
                                cx.notify();
                            }),
                        ),
                );
                row_ix += 1;
            }
            for (pid, pname, pdesc) in self.plugin_commands.clone() {
                let full = format!("/{pid}:{pname}");
                if !q.is_empty()
                    && !full.to_lowercase().contains(&q)
                    && !pdesc.to_lowercase().contains(&q)
                {
                    continue;
                }
                let full_owned = full.clone();
                list = list.child(
                    div()
                        .id(("help-plugin", row_ix))
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|d| d.bg(th.hover))
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(th.text)
                                        .child(full_owned.clone()),
                                )
                                .child(
                                    div()
                                        .rounded(px(4.))
                                        .bg(th.accent_soft)
                                        .px(px(5.))
                                        .py(px(1.))
                                        .text_size(px(11.))
                                        .text_color(th.accent)
                                        .child("plugin"),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .justify_end()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(pdesc),
                                ),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.help_open = false;
                                if !this.execute_slash(&full_owned, cx) {
                                    this.input_refill_pending =
                                        Some(format!("{full_owned} "));
                                }
                                cx.notify();
                            }),
                        ),
                );
                row_ix += 1;
            }
            div()
                .id("help-overlay")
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
                        .max_h(relative(0.82))
                        .rounded(px(12.))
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
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.text)
                                .child(t(locale, "settings.toolsDialogs.helpTitle")),
                        )
                        .child(
                            div()
                                .mx(px(22.))
                                .mt(px(8.))
                                .px(px(12.))
                                .py(px(8.))
                                .border(px(0.5))
                                .border_color(th.line)
                                .rounded(px(8.))
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(th.text)
                                        .child(t(locale, "settings.toolsDialogs.helpShortcutsTitle")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(t(locale, "settings.toolsDialogs.helpShortcutOptimize")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(t(locale, "settings.toolsDialogs.helpShortcutSteer")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(th.faint)
                                        .child(t(locale, "settings.toolsDialogs.helpShortcutInterrupt")),
                                ),
                        )
                        .child(
                            div()
                                .px(px(22.))
                                .pt(px(12.))
                                .child(
                                    div()
                                        .rounded(px(8.))
                                        .border(px(0.5))
                                        .border_color(th.line_strong)
                                        .px(px(8.))
                                        .py(px(6.))
                                        .child(
                                            Textarea::new(&self.help_input)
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
                                .border_t(px(0.5))
                                .border_color(th.line)
                                .flex()
                                .flex_row()
                                .justify_end()
                                .child(
                                    div()
                                        .px(px(12.))
                                        .py(px(6.))
                                        .rounded(px(8.))
                                        .border(px(0.5))
                                        .border_color(th.line)
                                        .cursor_pointer()
                                        .hover(|d| d.bg(th.hover))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(th.text)
                                                .child(t(locale, "common.close")),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                this.help_open = false;
                                                cx.notify();
                                            }),
                                        ),
                                ),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.help_open = false;
                        cx.notify();
                    }),
                )
                .into_any_element()
        };
        help_overlay
    }
}
