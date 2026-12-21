//! Prompt optimization review dialog (renderer/composer/PromptOptimizeDialog.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

impl Desktop {
    fn opt_btn(
        &self,
        id: &'static str,
        label: &'static str,
        primary: bool,
        th: Theme,
        cx: &mut Context<Self>,
        action: &'static str,
    ) -> AnyElement {
        div()
            .id(id)
            .flex_none()
            .px(px(12.))
            .py(px(5.))
            .rounded(px(6.))
            .border(px(0.5))
            .border_color(if primary { th.accent } else { th.line })
            .when(primary, |d| d.bg(th.accent))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(if primary { th.send_icon } else { th.text })
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _w, cx| {
                    this.optimize_dialog_action(action, cx);
                }),
            )
            .into_any_element()
    }

    pub fn optimize_dialog_action(&mut self, action: &str, cx: &mut Context<Self>) {
        let locale = self.locale();
        match action {
            "accept" => {
                if self.optimize_phase == "review" {
                    self.input_refill_pending = Some(self.optimize_rewritten.clone());
                    self.status = t(locale, "commands.optimize.done").to_string();
                }
                self.optimize_open = false;
                self.optimize_phase.clear();
            }
            "discard" | "cancel" => {
                self.optimize_open = false;
                self.optimize_phase.clear();
                if action == "cancel" {
                    self.status = t(locale, "commands.optimize.cancelled").to_string();
                }
            }
            "retry" => {
                if self.optimize_session_id.is_empty() || self.optimize_original.is_empty() {
                    self.optimize_open = false;
                    self.optimize_phase.clear();
                    cx.notify();
                    return;
                }
                let recent: Vec<String> = self
                    .lines
                    .iter()
                    .rev()
                    .filter(|l| l.kind == 0 || l.kind == 1)
                    .take(6)
                    .map(|l| l.text.clone())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                self.optimize_phase = "running".to_string();
                self.status = t(locale, "commands.optimize.running").to_string();
                let _ = self.cmd_tx.send(UiCmd::OptimizePrompt(
                    self.optimize_session_id.clone(),
                    self.optimize_original.clone(),
                    recent,
                ));
            }
            _ => {}
        }
        cx.notify();
    }

    fn opt_text_pane(
        &self,
        label: &'static str,
        text: &str,
        th: Theme,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.muted)
                    .child(label),
            )
            .child(
                div()
                    .id(label)
                    .min_h(px(180.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .p(px(10.))
                    .rounded(px(8.))
                    .border(px(0.5))
                    .border_color(th.line)
                    .bg(th.bg)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(th.text)
                    .whitespace_normal()
                    .child(text.to_string()),
            )
            .into_any_element()
    }

    pub fn optimize_dialog_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.optimize_open {
            return None;
        }
        let locale = self.locale();
        let mut col = div().flex().flex_col().gap(px(10.));
        col = col.child(
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(t(locale, "commands.optimize.reviewTitle")),
        );
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        match self.optimize_phase.as_str() {
            "running" => {
                col = col.child(
                    div()
                        .min_h(px(120.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child("◌")
                        .child(t(locale, "commands.optimize.running")),
                );
                foot = foot.child(self.opt_btn("opt-cancel", t(locale, "commands.optimize.cancel"), false, th, cx, "cancel"));
            }
            "timeout" => {
                col = col.child(
                    div()
                        .min_h(px(120.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(px(12.))
                        .text_size(px(13.))
                        .text_color(th.muted)
                        .child(t(locale, "commands.optimize.timedOut")),
                );
                foot = foot
                    .child(self.opt_btn("opt-discard", t(locale, "commands.optimize.discard"), false, th, cx, "discard"))
                    .child(self.opt_btn("opt-retry", t(locale, "commands.optimize.retry"), true, th, cx, "retry"));
            }
            _ => {
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(12.))
                        .child(self.opt_text_pane(t(locale, "commands.optimize.reviewOriginal"), &self.optimize_original, th))
                        .child(self.opt_text_pane(t(locale, "commands.optimize.reviewRewritten"), &self.optimize_rewritten, th)),
                );
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "commands.optimize.reviewHint")),
                );
                foot = foot
                    .child(self.opt_btn("opt-discard", t(locale, "commands.optimize.discard"), false, th, cx, "discard"))
                    .child(self.opt_btn("opt-accept", t(locale, "commands.optimize.accept"), true, th, cx, "accept"));
            }
        }
        col = col.child(foot);
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(10.))
                .border(px(0.5))
                .border_color(th.line)
                .bg(th.raised)
                .shadow_sm()
                .px(px(16.))
                .py(px(12.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _ev, _w, cx| {
                        cx.stop_propagation();
                    }),
                )
                .child(col)
                .into_any_element(),
        )
    }
}