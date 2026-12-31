//! Desktop methods ported from chat/QuestionCard.rs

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

    pub fn pending_questions(&self) -> Vec<PendingQuestionItem> {
        self.pending
            .as_ref()
            .filter(|p| p.kind == "question")
            .map(|p| parse_pending_questions(&p.request))
            .unwrap_or_default()
    }

    pub fn question_answer_answered(&self, item: &PendingQuestionItem) -> bool {
        match self.question_answers.get(&item.id) {
            None => false,
            Some(QuestionAnswerState::Single(_)) => true,
            Some(QuestionAnswerState::Multi(ids)) => !ids.is_empty(),
            Some(QuestionAnswerState::MultiWithOther(ids, text)) => {
                !ids.is_empty() || !text.trim().is_empty()
            }
            Some(QuestionAnswerState::Other(text)) => !text.trim().is_empty(),
        }
    }

    pub fn question_can_submit(&self) -> bool {
        let items = self.pending_questions();
        !items.is_empty() && items.iter().all(|item| self.question_answer_answered(item))
    }

    pub fn question_apply_other_text(&mut self, item: &PendingQuestionItem, text: String) {
        let qid = item.id.clone();
        self.question_other_texts.insert(qid.clone(), text.clone());
        if item.multi_select {
            let ids = match self.question_answers.get(&qid) {
                Some(QuestionAnswerState::Multi(ids)) => ids.clone(),
                Some(QuestionAnswerState::MultiWithOther(ids, _)) => ids.clone(),
                _ => Vec::new(),
            };
            self.question_answers
                .insert(qid, QuestionAnswerState::MultiWithOther(ids, text));
        } else {
            self.question_answers.insert(qid, QuestionAnswerState::Other(text));
        }
    }

    pub fn question_pick_other(&mut self, cx: &mut Context<Self>) {
        let items = self.pending_questions();
        let Some(item) = items.get(self.question_step).cloned() else {
            return;
        };
        if !item.allow_other {
            return;
        }
        let text = if self.question_other_qid == item.id {
            self.question_other.read(cx).value().to_string()
        } else {
            self.question_other_texts.get(&item.id).cloned().unwrap_or_default()
        };
        self.question_other_qid = item.id.clone();
        self.question_apply_other_text(&item, text);
    }

    pub fn question_sync_other_typed(&mut self, cx: &mut Context<Self>) {
        let items = self.pending_questions();
        let Some(item) = items.get(self.question_step).cloned() else {
            return;
        };
        if !item.allow_other || self.question_other_qid != item.id {
            return;
        }
        let text = self.question_other.read(cx).value().to_string();
        if self.question_other_texts.get(&item.id) == Some(&text) {
            return;
        }
        self.question_apply_other_text(&item, text);
    }

    pub fn question_pick_single(&mut self, qid: &str, option_id: &str) {
        let same = matches!(self.question_answers.get(qid), Some(QuestionAnswerState::Single(id)) if id == option_id);
        if same {
            self.question_answers.remove(qid);
        } else {
            self.question_answers
                .insert(qid.to_string(), QuestionAnswerState::Single(option_id.to_string()));
        }
    }

    pub fn question_toggle_multi(&mut self, qid: &str, option_id: &str) {
        let mut ids: Vec<String> = match self.question_answers.get(qid) {
            Some(QuestionAnswerState::Multi(ids)) => ids.clone(),
            Some(QuestionAnswerState::MultiWithOther(ids, _)) => ids.clone(),
            _ => Vec::new(),
        };
        if let Some(pos) = ids.iter().position(|id| id == option_id) {
            ids.remove(pos);
        } else {
            ids.push(option_id.to_string());
        }
        let other_text = match self.question_answers.get(qid) {
            Some(QuestionAnswerState::MultiWithOther(_, text)) => text.clone(),
            _ => String::new(),
        };
        if other_text.is_empty() {
            self.question_answers.insert(qid.to_string(), QuestionAnswerState::Multi(ids));
        } else {
            self.question_answers
                .insert(qid.to_string(), QuestionAnswerState::MultiWithOther(ids, other_text));
        }
    }

    pub fn question_go_to_step(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.question_step = step;
        self.question_highlight = 0;
        let items = self.pending_questions();
        let text = items
            .get(step)
            .and_then(|item| self.question_other_texts.get(&item.id).cloned())
            .unwrap_or_default();
        self.question_other_qid = items.get(step).map(|item| item.id.clone()).unwrap_or_default();
        let input = self.question_other.clone();
        input.update(cx, |state, cx| {
            state.set_value(&text, window, cx);
        });
    }

    pub fn question_focus_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.question_other.clone();
        input.update(cx, |state, cx| {
            state.focus(window, cx);
        });
    }

    pub fn question_wire_answers(&self) -> Value {
        let wire_of = |answer: &QuestionAnswerState| -> Value {
            match answer {
                QuestionAnswerState::Single(option_id) => {
                    json!({ "kind": "single", "option_id": option_id })
                }
                QuestionAnswerState::Multi(option_ids) => {
                    json!({ "kind": "multi", "option_ids": option_ids })
                }
                QuestionAnswerState::Other(text) => json!({ "kind": "other", "text": text }),
                QuestionAnswerState::MultiWithOther(option_ids, other_text) => json!({
                    "kind": "multi_with_other",
                    "option_ids": option_ids,
                    "other_text": other_text
                }),
            }
        };
        let mut out = serde_json::Map::new();
        for item in self.pending_questions() {
            if let Some(answer) = self.question_answers.get(&item.id) {
                out.insert(item.id.clone(), wire_of(answer));
            }
        }
        for (qid, answer) in self.question_answers.iter() {
            if !out.contains_key(qid) {
                out.insert(qid.clone(), wire_of(answer));
            }
        }
        Value::Object(out)
    }

    pub fn question_submit(&mut self, cx: &mut Context<Self>, method: &str) {
        if !self.question_busy.is_empty() {
            return;
        }
        if !self.question_can_submit() {
            return;
        }
        let Some(info) = self.pending.clone() else {
            return;
        };
        self.question_busy = "answer".to_string();
        let _ = self.cmd_tx.session(self.selected.as_deref().unwrap_or("")).send(UiCmd::QuestionAnswer(
            info.iid.clone(),
            self.question_wire_answers(),
            method.to_string(),
        ));
        if cfg!(debug_assertions) && info.iid.starts_with("fixture-") {
            self.pending = None;
            self.question_busy.clear();
            self.question_iid.clear();
        }
    }

    pub fn question_dismiss(&mut self, cx: &mut Context<Self>) {
        if !self.question_busy.is_empty() {
            return;
        }
        let Some(info) = self.pending.clone() else {
            return;
        };
        self.question_busy = "dismiss".to_string();
        let _ = self.cmd_tx.session(self.selected.as_deref().unwrap_or("")).send(UiCmd::QuestionDismiss(info.iid.clone()));
        if cfg!(debug_assertions) && info.iid.starts_with("fixture-") {
            self.pending = None;
            self.question_busy.clear();
            self.question_iid.clear();
        }
        let _ = cx;
    }

    pub fn seed_question_recommended(&mut self, info: &ApprovalInfo) {
        let items = parse_pending_questions(&info.request);
        for item in &items {
            if self.question_answers.contains_key(&item.id) {
                continue;
            }
            let recommended: Vec<String> = item
                .options
                .iter()
                .filter(|opt| question_answer_is_recommended(&opt.label))
                .map(|opt| opt.id.clone())
                .collect();
            if recommended.is_empty() {
                continue;
            }
            if item.multi_select {
                self.question_answers
                    .insert(item.id.clone(), QuestionAnswerState::Multi(recommended));
            } else {
                self.question_answers.insert(
                    item.id.clone(),
                    QuestionAnswerState::Single(recommended[0].clone()),
                );
            }
        }
    }

    pub fn set_pending_interaction(&mut self, pending: Option<ApprovalInfo>) {
        self.approving = false;
        self.approval_pending = String::new();
        let changed = match (&pending, &self.pending) {
            (Some(next), Some(cur)) => next.iid != cur.iid,
            (Some(_), None) => true,
            _ => false,
        };
        if changed {
            self.approval_expanded = false;
            self.approval_browser_details = false;
        }
        if pending.is_none() {
            self.approval_feedback_open = false;
            self.approval_minimized = false;
            self.approval_expanded = false;
            self.approval_browser_details = false;
        }
        let question_changed = match (&pending, &self.pending) {
            (Some(next), Some(cur)) => next.iid != cur.iid || next.kind != cur.kind,
            (Some(_), None) => true,
            (None, Some(_)) => true,
            _ => false,
        };
        if question_changed {
            self.question_step = 0;
            self.question_minimized = false;
            self.question_highlight = 0;
            self.question_answers.clear();
            self.question_other_qid.clear();
            self.question_other_texts.clear();
            self.question_other_pending = Some(String::new());
            self.question_busy.clear();
            self.question_iid.clear();
            if let Some(info) = &pending {
                if info.kind == "question" {
                    self.question_iid = info.iid.clone();
                    self.seed_question_recommended(info);
                }
            }
        } else if let Some(info) = &pending {
            if info.kind == "question" {
                let total = parse_pending_questions(&info.request).len();
                if self.question_step >= total && total > 0 {
                    self.question_step = 0;
                }
                self.seed_question_recommended(info);
            }
        }
        self.pending = pending;
    }

    pub fn question_card_element(
        &mut self,
        info: &ApprovalInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let th = theme_for_scheme(&self.theme_scheme);
        let items = parse_pending_questions(&info.request);
        let total = items.len();
        if total == 0 {
            return div().into_any_element();
        }
        let step = self.question_step.min(total - 1);
        let current = items[step].clone();
        if let Some(text) = self.question_other_pending.take() {
            self.question_other_qid = current.id.clone();
            let input = self.question_other.clone();
            input.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        let busy = !self.question_busy.is_empty();
        let current_answered = self.question_answer_answered(&current);
        let can_submit = self.question_can_submit();
        let selected = |option_id: &str| match self.question_answers.get(&current.id) {
            Some(QuestionAnswerState::Single(id)) => id == option_id,
            Some(QuestionAnswerState::Multi(ids)) => ids.iter().any(|id| id == option_id),
            Some(QuestionAnswerState::MultiWithOther(ids, _)) => {
                ids.iter().any(|id| id == option_id)
            }
            _ => false,
        };
        let other_selected = matches!(
            self.question_answers.get(&current.id),
            Some(QuestionAnswerState::Other(_)) | Some(QuestionAnswerState::MultiWithOther(_, _))
        );
        let mut card = div()
            .w_full()
            .rounded(px(20.))
            .bg(th.bg)
            .border(px(1.))
            .border_color(th.line)
            .shadow(vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, 0.07),
                offset: point(px(0.0), px(5.0)),
                blur_radius: px(16.0),
                spread_radius: px(-4.0),
                inset: false,
            }])
            .flex()
            .flex_col();
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .px(px(16.))
            .pt(px(16.))
            .when(self.question_minimized, |d| d.pb(px(12.)).cursor_pointer())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    if this.question_minimized {
                        this.question_minimized = false;
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .w(px(22.))
                    .h(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child("?"),
            );
        if total > 1 {
            header = header.child(
                div()
                    .w(px(20.))
                    .h(px(20.))
                    .flex_none()
                    .rounded(px(4.))
                    .bg(th.subtle)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(format!("{}", step + 1)),
            );
        }
        header = header.child(
            div()
                .flex_1()
                .min_w_0()
                .when(self.question_minimized, |d| d.truncate())
                .text_size(px(16.))
                .line_height(px(22.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(current.question.clone()),
        );
        header = header.child(
            div()
                .id("question-min-btn")
                .w(px(26.))
                .h(px(26.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .text_color(th.muted)
                .hover(|d| d.bg(th.hover).text_color(th.text))
                .cursor_pointer()
                .child(if self.question_minimized { "⌃" } else { "−" })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        cx.stop_propagation();
                        this.question_minimized = !this.question_minimized;
                        cx.notify();
                    }),
                ),
        );
        header = header.child(
            div()
                .id("question-close-btn")
                .w(px(26.))
                .h(px(26.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .text_color(th.muted)
                .hover(|d| d.bg(th.hover).text_color(th.text))
                .cursor_pointer()
                .when(busy, |d| d.opacity(0.55))
                .child("×")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        cx.stop_propagation();
                        this.question_dismiss(cx);
                        cx.notify();
                    }),
                ),
        );
        card = card.child(header);
        if !self.question_minimized {
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(16.))
                .pt(px(10.));
            if !current.body.is_empty() {
                let base_text_style = window.text_style();
                for block in markdown_blocks(&current.body, th, &base_text_style) {
                    body = body.child(block);
                }
            }
            let mut opts = div().flex().flex_col().w_full();
            for (oi, opt) in current.options.iter().enumerate() {
                let is_selected = selected(&opt.id);
                let is_highlighted = current.multi_select && oi == self.question_highlight;
                let qid = current.id.clone();
                let oid = opt.id.clone();
                let mut text_col = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(th.text)
                            .child(opt.label.clone()),
                    );
                if !opt.description.is_empty() {
                    text_col = text_col.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(th.muted)
                            .child(opt.description.clone()),
                    );
                }
                let mut orow = div()
                    .id(("question-option", oi))
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .when(
                        (!current.multi_select && is_selected) || is_highlighted,
                        |d| d.bg(th.hover),
                    )
                    .child(text_col);
                if current.multi_select {
                    let mut glyph = div()
                        .w(px(22.))
                        .h(px(22.))
                        .flex_none()
                        .rounded(px(3.))
                        .border(px(1.2))
                        .border_color(th.faint)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(th.text);
                    if is_selected {
                        glyph = glyph.child("✓");
                    }
                    orow = orow.child(glyph);
                }
                if oi < 9 {
                    orow = orow.child(
                        div()
                            .w(px(22.))
                            .h(px(22.))
                            .flex_none()
                            .rounded(px(4.))
                            .bg(th.subtle)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(format!("{}", oi + 1)),
                    );
                }
                orow = orow.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        if !this.question_busy.is_empty() {
                            return;
                        }
                        this.question_highlight = oi;
                        if this
                            .pending_questions()
                            .get(this.question_step)
                            .map(|item| item.multi_select)
                            .unwrap_or(false)
                        {
                            this.question_toggle_multi(&qid, &oid);
                        } else {
                            this.question_pick_single(&qid, &oid);
                        }
                        cx.notify();
                    }),
                );
                opts = opts.child(orow);
            }
            if current.allow_other {
                let other_index = current.options.len();
                let other_label = if current.other_label.is_empty() {
                    t(self.locale(), "question.otherLabel").to_string()
                } else {
                    current.other_label.clone()
                };
                let mut other_text_col = div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(th.text)
                            .child(other_label),
                    );
                if !current.other_description.is_empty() {
                    other_text_col = other_text_col.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(th.muted)
                            .child(current.other_description.clone()),
                    );
                }
                let mut other_row = div()
                    .id(("question-option-other", other_index))
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .when(
                        other_selected
                            || (current.multi_select && self.question_highlight == other_index),
                        |d| d.bg(th.hover),
                    )
                    .child(other_text_col)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded(px(6.))
                            .border(px(1.))
                            .border_color(th.line)
                            .px(px(6.))
                            .py(px(4.))
                            .child(
                                Textarea::new(&self.question_other)
                                    .appearance(false)
                                    .bordered(false)
                                    .w_full(),
                            ),
                    );
                if current.multi_select {
                    let mut glyph = div()
                        .w(px(22.))
                        .h(px(22.))
                        .flex_none()
                        .rounded(px(3.))
                        .border(px(1.2))
                        .border_color(th.faint)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(th.text);
                    if other_selected {
                        glyph = glyph.child("✓");
                    }
                    other_row = other_row.child(glyph);
                }
                if current.options.len() < 9 {
                    other_row = other_row.child(
                        div()
                            .w(px(22.))
                            .h(px(22.))
                            .flex_none()
                            .rounded(px(4.))
                            .bg(th.subtle)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(format!("{}", other_index + 1)),
                    );
                }
                other_row = other_row.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, window, cx| {
                        if !this.question_busy.is_empty() {
                            return;
                        }
                        this.question_pick_other(cx);
                        this.question_highlight = other_index;
                        this.question_focus_other(window, cx);
                        cx.notify();
                    }),
                );
                opts = opts.child(other_row);
            }
            body = body.child(opts);
            card = card.child(body);
            let mut footer = div()
                .mt(px(10.))
                .px(px(16.))
                .pb(px(16.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .justify_end();
            if total > 1 {
                let back_disabled = step == 0 || busy;
                footer = footer.child(
                    div()
                        .id("question-back-btn")
                        .h(px(36.))
                        .px(px(16.))
                        .rounded(px(8.))
                        .bg(th.bg)
                        .border(px(1.))
                        .border_color(th.line_strong)
                        .shadow_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(back_disabled, |d| d.opacity(0.55))
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(th.text)
                                .child(t(self.locale(), "question.back")),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, window, cx| {
                                if !this.question_busy.is_empty() || this.question_step == 0 {
                                    return;
                                }
                                let prev = this.question_step - 1;
                                this.question_go_to_step(prev, window, cx);
                                cx.notify();
                            }),
                        ),
                );
            }
            footer = footer.child(
                div()
                    .id("question-dismiss-btn")
                    .h(px(36.))
                    .px(px(16.))
                    .rounded(px(8.))
                    .bg(th.bg)
                    .border(px(1.))
                    .border_color(th.line_strong)
                    .shadow_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .when(busy, |d| d.opacity(0.55))
                    .when(self.question_busy == "dismiss", |row| {
                        row.child(div().text_size(px(14.)).text_color(th.text).child("◌"))
                    })
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(th.text)
                            .child(t(self.locale(), "question.dismiss")),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.question_dismiss(cx);
                            cx.notify();
                        }),
                    ),
            );
            let is_last = step >= total - 1;
            let main_disabled = if is_last {
                !can_submit || busy
            } else {
                !current_answered || busy
            };
            let main_label = if is_last {
                "question.submit"
            } else {
                "question.nextQuestion"
            };
            footer = footer.child(
                div()
                    .id("question-main-btn")
                    .h(px(36.))
                    .px(px(16.))
                    .rounded(px(8.))
                    .bg(th.send_bg)
                    .shadow_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .when(main_disabled, |d| d.opacity(0.55))
                    .when(self.question_busy == "answer", |row| {
                        row.child(
                            div()
                                .text_size(px(14.))
                                .text_color(th.send_icon)
                                .child("◌"),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.send_icon)
                            .child(t(self.locale(), main_label)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            if !this.question_busy.is_empty() {
                                return;
                            }
                            let items = this.pending_questions();
                            let total_now = items.len();
                            let step_now = this.question_step.min(total_now.saturating_sub(1));
                            let cur_answered = items
                                .get(step_now)
                                .map(|item| this.question_answer_answered(item))
                                .unwrap_or(false);
                            if step_now < total_now.saturating_sub(1) && cur_answered {
                                this.question_go_to_step(step_now + 1, window, cx);
                            } else {
                                this.question_submit(cx, "click");
                            }
                            cx.notify();
                        }),
                    ),
            );
            card = card.child(footer);
        }
        card.into_any_element()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionAnswerValue {
    Single(String),
    Multi(Vec<String>),
    Other(String),
    MultiWithOther { option_ids: Vec<String>, other_text: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionOptionItem {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionPromptItem {
    pub id: String,
    pub multi_select: bool,
    pub allow_other: bool,
    pub options: Vec<QuestionOptionItem>,
}

pub trait QuestionCardHost {
    fn question_id(&self) -> String;
    fn questions(&self) -> Vec<QuestionPromptItem>;
    fn busy(&self) -> bool;
    fn emit_answer(&mut self, question_id: &str, answers: &std::collections::BTreeMap<String, QuestionAnswerValue>);
    fn emit_dismiss(&mut self, question_id: &str);
    fn focus_other_input(&mut self);
}

#[derive(Default)]
pub struct DesktopQuestionCardHost {
    pub id: String,
    pub items: Vec<QuestionPromptItem>,
    pub is_busy: bool,
    pub dismissed: bool,
    pub other_focused: bool,
}

impl QuestionCardHost for DesktopQuestionCardHost {
    fn question_id(&self) -> String { self.id.clone() }
    fn questions(&self) -> Vec<QuestionPromptItem> { self.items.clone() }
    fn busy(&self) -> bool { self.is_busy }
    fn emit_answer(&mut self, _question_id: &str, _answers: &std::collections::BTreeMap<String, QuestionAnswerValue>) {}
    fn emit_dismiss(&mut self, _question_id: &str) { self.dismissed = true; }
    fn focus_other_input(&mut self) { self.other_focused = true; }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionCardController {
    pub step: usize,
    pub minimized: bool,
    pub pane_mounted: bool,
    pub pane_animating: bool,
    pub answers: std::collections::BTreeMap<String, QuestionAnswerValue>,
    pub other_texts: std::collections::BTreeMap<String, String>,
    pub highlight: usize,
    pub suppress_key_scroll_follow: bool,
}

impl QuestionCardController {
    pub fn settle_pane(&mut self, open: bool) {
        self.pane_mounted = open;
        self.pane_animating = false;
    }

    pub fn run_pane(&mut self, open: bool) {
        self.pane_animating = true;
        self.settle_pane(open);
    }

    pub fn expand_from_bar(&mut self) {
        if self.minimized {
            self.minimized = false;
            self.pane_mounted = true;
        }
    }

    pub fn go_back(&mut self) {
        if self.step > 0 {
            self.step -= 1;
        }
    }

    pub fn go_next(&mut self, total: usize) {
        if self.step + 1 < total {
            self.step += 1;
        }
    }

    pub fn is_question_answered(&self, qid: &str) -> bool {
        match self.answers.get(qid) {
            None => false,
            Some(QuestionAnswerValue::Single(_)) => true,
            Some(QuestionAnswerValue::Multi(ids)) => !ids.is_empty(),
            Some(QuestionAnswerValue::Other(text)) => !text.trim().is_empty(),
            Some(QuestionAnswerValue::MultiWithOther { option_ids, other_text }) => {
                !option_ids.is_empty() || !other_text.trim().is_empty()
            }
        }
    }

    pub fn is_current_answered(&self, host: &dyn QuestionCardHost) -> bool {
        host.questions()
            .get(self.step)
            .is_some_and(|q| self.is_question_answered(&q.id))
    }

    pub fn is_recommended_option(label: &str) -> bool {
        let t = label.trim().to_ascii_lowercase();
        t.ends_with("(recommended)")
            || t.ends_with("（recommended）")
            || t.ends_with("(推荐)")
            || t.ends_with("（推荐）")
    }

    pub fn seed_recommended_answers(&mut self, host: &dyn QuestionCardHost) {
        for q in host.questions() {
            if self.answers.contains_key(&q.id) {
                continue;
            }
            let rec: Vec<String> = q
                .options
                .iter()
                .filter(|o| Self::is_recommended_option(&o.label))
                .map(|o| o.id.clone())
                .collect();
            if rec.is_empty() {
                continue;
            }
            let val = if q.multi_select {
                QuestionAnswerValue::Multi(rec)
            } else {
                QuestionAnswerValue::Single(rec[0].clone())
            };
            self.answers.insert(q.id, val);
        }
    }

    pub fn pick_single(&mut self, qid: &str, option_id: &str) {
        if matches!(self.answers.get(qid), Some(QuestionAnswerValue::Single(id)) if id == option_id) {
            self.answers.remove(qid);
        } else {
            self.answers
                .insert(qid.to_string(), QuestionAnswerValue::Single(option_id.to_string()));
        }
    }

    pub fn toggle_multi(&mut self, qid: &str, option_id: &str) {
        let (mut ids, other_text) = match self.answers.get(qid) {
            Some(QuestionAnswerValue::Multi(ids)) => (ids.clone(), String::new()),
            Some(QuestionAnswerValue::MultiWithOther { option_ids, other_text }) => {
                (option_ids.clone(), other_text.clone())
            }
            _ => (Vec::new(), String::new()),
        };
        if let Some(pos) = ids.iter().position(|id| id == option_id) {
            ids.remove(pos);
        } else {
            ids.push(option_id.to_string());
        }
        let next = if !other_text.is_empty() {
            QuestionAnswerValue::MultiWithOther { option_ids: ids, other_text }
        } else {
            QuestionAnswerValue::Multi(ids)
        };
        self.answers.insert(qid.to_string(), next);
    }

    pub fn pick_other(&mut self, host: &dyn QuestionCardHost, qid: &str) {
        let Some(q) = host.questions().into_iter().find(|q| q.id == qid) else {
            return;
        };
        let text = self.other_texts.get(qid).cloned().unwrap_or_default();
        if q.multi_select {
            let ids = match self.answers.get(qid) {
                Some(QuestionAnswerValue::Multi(ids)) => ids.clone(),
                Some(QuestionAnswerValue::MultiWithOther { option_ids, .. }) => option_ids.clone(),
                _ => Vec::new(),
            };
            self.answers.insert(
                qid.to_string(),
                QuestionAnswerValue::MultiWithOther { option_ids: ids, other_text: text },
            );
        } else {
            self.answers
                .insert(qid.to_string(), QuestionAnswerValue::Other(text));
        }
    }

    pub fn select_other(&mut self, host: &mut dyn QuestionCardHost, qid: &str) {
        self.pick_other(host, qid);
        host.focus_other_input();
    }

    pub fn is_selected(&self, qid: &str, option_id: &str) -> bool {
        match self.answers.get(qid) {
            Some(QuestionAnswerValue::Single(id)) => id == option_id,
            Some(QuestionAnswerValue::Multi(ids)) => ids.iter().any(|id| id == option_id),
            Some(QuestionAnswerValue::MultiWithOther { option_ids, .. }) => {
                option_ids.iter().any(|id| id == option_id)
            }
            _ => false,
        }
    }

    pub fn is_other_selected(&self, qid: &str) -> bool {
        matches!(
            self.answers.get(qid),
            Some(QuestionAnswerValue::Other(_) | QuestionAnswerValue::MultiWithOther { .. })
        )
    }

    pub fn can_submit(&self, host: &dyn QuestionCardHost) -> bool {
        host.questions()
            .iter()
            .all(|q| self.is_question_answered(&q.id))
    }

    pub fn submit(&self, host: &mut dyn QuestionCardHost) {
        if host.busy() || !self.can_submit(host) {
            return;
        }
        let qid = host.question_id();
        host.emit_answer(&qid, &self.answers);
    }

    pub fn dismiss(&self, host: &mut dyn QuestionCardHost) {
        if host.busy() {
            return;
        }
        let qid = host.question_id();
        host.emit_dismiss(&qid);
    }

    pub fn scroll_into_scrollport(scroll_top: f64, client_height: f64, el_top: f64, el_height: f64) -> f64 {
        let bottom = el_top + el_height;
        if el_height >= client_height || el_top < scroll_top {
            el_top
        } else if bottom > scroll_top + client_height {
            bottom - client_height
        } else {
            scroll_top
        }
    }

    pub fn scroll_key_row_into_view(&self) -> usize {
        self.highlight
    }

    pub fn handle_keydown(
        &mut self,
        host: &mut dyn QuestionCardHost,
        key: &str,
        in_field: bool,
        in_card: bool,
        has_modifier: bool,
    ) -> bool {
        if has_modifier || host.busy() {
            return false;
        }
        let questions = host.questions();
        let total = questions.len();
        if key == "Enter" {
            if self.minimized || (in_field && !in_card) {
                return false;
            }
            if self.step + 1 < total && self.is_current_answered(host) {
                self.go_next(total);
            } else if self.can_submit(host) {
                self.submit(host);
            }
            return true;
        }
        if key == "Escape" {
            if in_field && !in_card {
                return false;
            }
            self.dismiss(host);
            return true;
        }
        if in_field || self.minimized {
            return false;
        }
        let Some(q) = questions.get(self.step) else {
            return false;
        };
        let count = q.options.len() + usize::from(q.allow_other);
        if key == "ArrowDown" || key == "ArrowUp" {
            if count == 0 {
                return false;
            }
            let next = if key == "ArrowDown" {
                (self.highlight + 1).min(count - 1)
            } else {
                self.highlight.saturating_sub(1)
            };
            self.highlight = next;
            if let Some(opt) = q.options.get(next) {
                if !q.multi_select {
                    self.pick_single(&q.id, &opt.id);
                }
            } else if q.allow_other && !q.multi_select {
                self.pick_other(host, &q.id);
            }
            return true;
        }
        if key == " " && q.multi_select {
            if let Some(opt) = q.options.get(self.highlight) {
                self.toggle_multi(&q.id, &opt.id);
            } else if q.allow_other {
                self.pick_other(host, &q.id);
            }
            return true;
        }
        if key.len() == 1 {
            if let Ok(num) = key.parse::<usize>() {
                if (1..=9).contains(&num) {
                    let idx = num - 1;
                    if let Some(opt) = q.options.get(idx) {
                        self.highlight = idx;
                        if q.multi_select {
                            self.toggle_multi(&q.id, &opt.id);
                        } else {
                            self.pick_single(&q.id, &opt.id);
                        }
                        return true;
                    } else if q.allow_other && idx == q.options.len() {
                        self.highlight = idx;
                        self.select_other(host, &q.id);
                        return true;
                    }
                }
            }
        }
        false
    }
}
