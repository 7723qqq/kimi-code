//! Desktop methods ported from renderer/components/feedback/TurnFeedbackPopover.rs

#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::api::*;
use crate::pathEncoding::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

impl Desktop {

    pub fn fb_popover_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (turn_id, reply_id) = self.fb_popover.clone()?;
        let target = self.native_feedback.popover.as_ref()?;
        if target.session_id() != self.selected.as_deref() { return None; }
        let entry = self.native_feedback.entry(target)?;
        let pending = entry.pending;
        let feedback_id = entry.feedback_id;
        let retry_creation = !pending && feedback_id.is_none() && entry.error.is_some();
        let failure = entry.error.clone();
        let locale = self.locale();
        let detail = self.fb_detail_in.read(cx).value().to_string();
        let detail_len = detail.chars().count();
        let over_limit = detail_len > 2000;
        let can_submit = !self.fb_reasons.is_empty() && !over_limit && !pending && feedback_id.is_some();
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
                                this.native_feedback.popover = None;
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
                    .border(px(1.))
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
        if let Some(error) = failure {
            col = col.child(div().text_size(px(12.)).text_color(th.danger).child(error));
        }
        if retry_creation {
            let retry_turn = turn_id.clone();
            let retry_reply = reply_id.clone();
            col = col.child(div().id("fb-popover-retry-create").cursor_pointer().text_color(th.accent)
                .child(t(locale, "hdr.retry")).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    this.submit_native_turn_feedback(retry_turn.clone(), retry_reply.clone(), "down");
                    cx.notify();
                })));
        }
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
                                let tag = if this.locale() == Locale::Zh { "zh" } else { "en" };
                                let url = crate::apps::desktop::src::renderer::components::feedback::FeedbackGuideLink::guide_href(tag, None, None);
                                open_url(&url);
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
                                let ready = this.native_turn_feedback_target(&turn_id, &reply_id)
                                    .filter(|target| this.native_feedback.popover.as_ref() == Some(target))
                                    .and_then(|target| this.native_feedback.entry(&target))
                                    .is_some_and(|entry| !entry.pending && entry.feedback_id.is_some());
                                if !ready { return; }
                                let mut body = json!({
                                    "kind": "details",
                                    "reasons": this.fb_reasons.clone(),
                                    "upload_session": this.fb_include_session,
                                });
                                if !detail_now.is_empty() {
                                    body["content"] = Value::String(detail_now);
                                }
                                this.submit_native_feedback_details(body);
                                cx.notify();
                            }),
                        ),
                ),
        );
        Some(
            div()
                .mx(px(16.))
                .mt(px(8.))
                .rounded(px(18.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.bg)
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
        self.submit_native_turn_feedback(turn_id, reply_id, rating);
        cx.notify();
    }
}

pub const FEEDBACK_DESCRIPTION_LIMIT: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeedbackPopoverPosition {
    pub top: f64,
    pub left: f64,
    pub max_height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackPopoverState {
    pub selected: Vec<String>,
    pub detail: String,
    pub initial_contact: String,
    pub contact: String,
    pub contact_edited: bool,
    pub contact_invalid: bool,
    pub include_session: bool,
    pub retry: bool,
    pub saving: bool,
    pub updating: bool,
    pub close_tracked: bool,
    pub position: Option<FeedbackPopoverPosition>,
}

impl FeedbackPopoverState {
    pub fn over_limit(&self) -> bool {
        self.detail.chars().count() > FEEDBACK_DESCRIPTION_LIMIT
    }

    pub fn can_submit(&self) -> bool {
        !self.selected.is_empty() && !self.over_limit() && !self.saving && !self.updating
    }

    pub fn has_draft(&self) -> bool {
        !self.selected.is_empty()
            || !self.detail.trim().is_empty()
            || self.contact.trim() != self.initial_contact
            || self.include_session
    }
}

pub fn clear_contact(state: &mut FeedbackPopoverState) -> bool {
    if state.updating {
        return false;
    }
    state.contact.clear();
    state.contact_invalid = false;
    true
}

pub fn escape(key: &str, is_composing: bool) -> bool {
    key == "Escape" && !is_composing
}

pub fn focus_contact(target_is_input: bool, target_in_button: bool, updating: bool) -> bool {
    !target_is_input && !target_in_button && !updating
}

pub fn focus_editor(target_is_input: bool, updating: bool) -> bool {
    !target_is_input && !updating
}

pub fn measure(
    anchor_top: f64,
    anchor_bottom: f64,
    anchor_left: f64,
    panel_width: f64,
    panel_height: f64,
    viewport_width: f64,
    viewport_height: f64,
) -> FeedbackPopoverPosition {
    let margin = 8.0;
    let below_top = (anchor_bottom + margin).max(margin);
    let above_bottom = (anchor_top - margin).min(viewport_height - margin);
    let below = viewport_height - margin - below_top;
    let above = above_bottom - margin;
    let opens_below = panel_height <= below || (panel_height > above && below >= above);
    let max_height = if opens_below { below } else { above }.max(1.0);
    let left = (anchor_left - margin)
        .min(viewport_width - panel_width - margin)
        .max(margin);
    let top = if opens_below {
        below_top
    } else {
        above_bottom - panel_height.min(max_height)
    };
    FeedbackPopoverPosition { top, left, max_height }
}

pub fn outside(in_panel: bool, in_anchor: bool, in_toast_host: bool) -> bool {
    !in_panel && !in_anchor && !in_toast_host
}

pub fn validate_contact(state: &mut FeedbackPopoverState) -> bool {
    let trimmed = state.contact.trim();
    let valid = trimmed.is_empty()
        || (trimmed.contains('@') && trimmed.len() <= 254 && !trimmed.contains(char::is_whitespace))
        || trimmed.chars().all(|c| c.is_ascii_digit() || c == '+' || c == '-' || c == ' ');
    state.contact_invalid = !valid;
    valid
}

pub fn toggle(state: &mut FeedbackPopoverState, id: &str) {
    if let Some(pos) = state.selected.iter().position(|r| r == id) {
        state.selected.remove(pos);
    } else {
        state.selected.push(id.to_string());
    }
}

pub fn submit(state: &mut FeedbackPopoverState) -> Option<Value> {
    if !state.can_submit() {
        return None;
    }
    if !validate_contact(state) {
        return None;
    }
    state.retry = false;
    let mut payload = json!({
        "reasons": state.selected.clone(),
        "content": state.detail.clone(),
        "includeSession": state.include_session,
    });
    let contact = state.contact.trim();
    if !contact.is_empty() {
        payload["contact"] = Value::String(contact.to_string());
    }
    Some(payload)
}

pub fn track_closed(
    state: &mut FeedbackPopoverState,
    reason: &str,
    form_source: &str,
    feedback_id: Option<&str>,
    session_id: &str,
    turn_id: &str,
    reply_id: &str,
    host_kind: &str,
) -> Option<Value> {
    if state.close_tracked {
        return None;
    }
    state.close_tracked = true;
    let has_text = !state.detail.trim().is_empty();
    let mut payload = json!({
        "outcome": if reason == "submitted" { "submitted" } else { "abandoned" },
        "close_reason": reason,
        "has_draft": state.has_draft(),
        "reason_count": state.selected.len(),
        "has_text": has_text,
        "over_limit": state.over_limit(),
        "form_source": form_source,
        "session_id": session_id,
        "turn_id": turn_id,
        "reply_id": reply_id,
        "host_kind": if host_kind == "ssh" { "ssh" } else { "local" },
    });
    if let Some(id) = feedback_id {
        payload["feedback_id"] = Value::String(id.to_string());
    }
    Some(payload)
}
