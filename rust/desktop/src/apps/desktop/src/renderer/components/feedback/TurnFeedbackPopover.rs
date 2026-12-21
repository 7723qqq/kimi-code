//! Desktop methods ported from renderer/components/feedback/TurnFeedbackPopover.rs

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

    pub fn fb_popover_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (turn_id, _reply_id) = self.fb_popover.clone()?;
        let locale = self.locale();
        let detail = self.fb_detail_in.read(cx).value().to_string();
        let detail_len = detail.chars().count();
        let over_limit = detail_len > 2000;
        let can_submit = !self.fb_reasons.is_empty() && !over_limit;
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(21.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.text)
                        .child(t(locale, "fb.detail_title")),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "fb.multiple")),
                )
                .child(
                    div()
                        .id("fb-popover-close")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(t(locale, "common.close"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.fb_popover = None;
                                this.fb_reasons.clear();
                                cx.notify();
                            }),
                        ),
                ),
        );
        let mut reason_row = div().flex().flex_row().flex_wrap().gap(px(6.));
        for (rix, (rid, key)) in [
            ("incorrect", "fb.reason_incorrect"),
            ("missed_instructions", "fb.reason_missed"),
            ("off_topic", "fb.reason_off_topic"),
            ("lost_context", "fb.reason_lost_context"),
            ("slow", "fb.reason_slow"),
            ("other", "fb.reason_other"),
        ]
        .iter()
        .enumerate()
        {
            let rid = *rid;
            let key = *key;
            let active = self.fb_reasons.iter().any(|r| r == rid);
            let rid_owned = rid.to_string();
            reason_row = reason_row.child(
                div()
                    .id(("fb-reason", rix))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded_full()
                    .border(px(0.5))
                    .border_color(if active { th.accent } else { th.line })
                    .when(active, |d| d.bg(th.accent_soft))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if active { th.accent } else { th.text })
                    .child(t(locale, key))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            if let Some(pos) =
                                this.fb_reasons.iter().position(|r| r == &rid_owned)
                            {
                                this.fb_reasons.remove(pos);
                            } else {
                                this.fb_reasons.push(rid_owned.clone());
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        col = col.child(reason_row);
        col = col.child(self.settings_input_el(&self.fb_detail_in, th));
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("fb-include-session")
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(format!(
                            "{} {}",
                            if self.fb_include_session { "☑" } else { "☐" },
                            t(locale, "fb.upload_conversation")
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.fb_include_session = !this.fb_include_session;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .id("fb-guide")
                        .px(px(8.))
                        .py(px(3.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.accent)
                        .child(t(locale, "fb.learn_more"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, _cx| {
                                let url = if this.locale() == Locale::Zh {
                                    "https://www.kimi.com/code/docs/kimi-code/feedback.html"
                                } else {
                                    "https://www.kimi.com/code/docs/en/kimi-code/feedback.html"
                                };
                                open_url(url);
                            }),
                        ),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("fb-popover-count")
                        .text_size(px(11.))
                        .text_color(if over_limit { th.danger } else { th.muted })
                        .child(format!("{detail_len} / 2000")),
                )
                .child(
                    div()
                        .id("fb-popover-submit")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .bg(th.accent)
                        .when(can_submit, |d| d.cursor_pointer())
                        .when(!can_submit, |d| d.opacity(0.45))
                        .text_size(px(13.))
                        .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                        .child(t(locale, "fb.submit_details"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let detail_now =
                                    this.fb_detail_in.read(cx).value().trim().to_string();
                                if this.fb_reasons.is_empty()
                                    || detail_now.chars().count() > 2000
                                {
                                    return;
                                }
                                let fid = this
                                    .last_turn_feedback
                                    .as_ref()
                                    .filter(|(t, _, _)| *t == turn_id)
                                    .map(|(_, _, f)| *f)
                                    .unwrap_or(0);
                                if fid == 0 {
                                    this.status =
                                        "评价尚未保存，请稍候再试".into();
                                    cx.notify();
                                    return;
                                }
                                let mut body = json!({
                                    "kind": "details",
                                    "reasons": this.fb_reasons.clone(),
                                    "upload_session": this.fb_include_session,
                                });
                                if !detail_now.is_empty() {
                                    body["content"] = Value::String(detail_now);
                                }
                                let _ =
                                    this.cmd_tx.send(UiCmd::FeedbackUpdate(fid, body));
                                this.fb_popover = None;
                                this.fb_reasons.clear();
                                cx.notify();
                            }),
                        ),
                ),
        );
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
                .child(col)
                .into_any_element(),
        )
    }

    pub fn turn_feedback(
        &mut self,
        turn_id: String,
        reply_id: String,
        rating: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(sid) = self.selected.clone() else {
            return;
        };
        if let Some((ltid, lrating, fid)) = self.last_turn_feedback.clone() {
            if fid != 0 {
                let _ = self
                    .cmd_tx
                    .send(UiCmd::FeedbackUpdate(fid, json!({ "kind": "cancel" })));
            }
            self.last_turn_feedback = None;
            if self.last_feedback_id == Some(fid) {
                self.last_feedback_id = None;
            }
            if ltid == turn_id && lrating == rating {
                if rating == "down" {
                    self.fb_popover = None;
                    self.fb_reasons.clear();
                }
                cx.notify();
                return;
            }
        }
        self.last_turn_feedback = Some((turn_id.clone(), rating.to_string(), 0));
        if rating == "down" {
            self.fb_popover = Some((turn_id.clone(), reply_id.clone()));
            self.fb_reasons.clear();
            self.fb_include_session = false;
            self.agent_prefill_pending
                .push((self.fb_detail_in.clone(), String::new()));
        } else {
            self.fb_popover = None;
            self.fb_reasons.clear();
        }
        let _ = self
            .cmd_tx
            .send(UiCmd::TurnFeedback(sid, turn_id, reply_id, rating.to_string()));
        cx.notify();
    }
}
