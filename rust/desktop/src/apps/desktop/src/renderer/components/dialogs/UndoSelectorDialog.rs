//! Desktop methods ported from renderer/components/dialogs/UndoSelectorDialog.rs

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

    pub fn undo_choices(&self) -> Vec<(String, String, String, Vec<UploadedFile>)> {
        self.undoable_openers()
            .into_iter()
            .rev()
            .map(|(turn_id, text, atts)| {
                let single: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let label = if single.is_empty() {
                    t(self.locale(), "undo.user_message").to_string()
                } else {
                    single
                };
                (turn_id, label, text, atts)
            })
            .collect()
    }

    pub fn undo_filtered(&self) -> Vec<(String, String, String, Vec<UploadedFile>)> {
        let choices = self.undo_choices();
        let needle = self.undo_query.trim().to_lowercase();
        if needle.is_empty() {
            return choices;
        }
        choices
            .into_iter()
            .filter(|(_, label, _, _)| label.to_lowercase().contains(&needle))
            .collect()
    }

    pub fn scroll_selected_into_view(&self) -> usize {
        let len = self.undo_filtered().len();
        self.undo_cursor.min(len.saturating_sub(1))
    }

    pub fn r#move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let last = self.undo_filtered().len().saturating_sub(1) as isize;
        let current = self.undo_cursor.min(last.max(0) as usize) as isize;
        self.undo_cursor = (current + delta).clamp(0, last.max(0)) as usize;
        let _ = self.scroll_selected_into_view();
        cx.notify();
    }

    pub fn submit(
        &mut self,
        choice: Option<(String, String, String, Vec<UploadedFile>)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(choice) = choice {
            self.undo_submit(choice, cx);
        }
    }

    pub fn on_keydown(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match key {
            "ArrowDown" => {
                self.r#move(1, cx);
                true
            }
            "ArrowUp" => {
                self.r#move(-1, cx);
                true
            }
            "Enter" => {
                let filtered = self.undo_filtered();
                let idx = self.scroll_selected_into_view();
                self.submit(filtered.get(idx).cloned(), cx);
                true
            }
            _ => false,
        }
    }

    pub fn undo_submit(
        &mut self,
        choice: (String, String, String, Vec<UploadedFile>),
        cx: &mut Context<Self>,
    ) {
        if !self.undo_selector_open {
            return;
        }
        self.undo_selector_open = false;
        if let Some(sid) = self.selected.clone() {
            let _ = self
                .cmd_tx
                .send(UiCmd::UndoTurn(sid, choice.0, choice.2, choice.3));
        }
        cx.notify();
    }

    pub fn undo_selector_el(&self, th: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.undo_selector_open {
            return None;
        }
        let locale = self.locale();
        let choices = self.undo_choices();
        let filtered = self.undo_filtered();
        let selected = self
            .undo_cursor
            .min(filtered.len().saturating_sub(1));
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(t(locale, "undo.title")),
        );
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(t(locale, "undo.hint")),
        );
        col = col.child(self.settings_input_el(&self.undo_query_in, th));
        if filtered.is_empty() {
            col = col.child(
                div()
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(t(
                        locale,
                        if choices.is_empty() {
                            "undo.nothing"
                        } else {
                            "undo.nomatch"
                        },
                    )),
            );
        } else {
            let mut list = div().flex().flex_col().gap(px(2.));
            for (i, choice) in filtered.iter().enumerate() {
                let is_sel = i == selected;
                let choice_owned = choice.clone();
                list = list.child(
                    div()
                        .id(("undo-row", i))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(if is_sel { th.line } else { hsla(0.0, 0.0, 0.0, 0.0) })
                        .when(is_sel, |d| d.bg(th.hover))
                        .text_size(px(13.))
                        .text_color(if is_sel || i < selected {
                            th.text
                        } else {
                            th.muted
                        })
                        .child(choice.1.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                this.undo_submit(choice_owned.clone(), cx);
                            }),
                        )
                        .on_mouse_move(cx.listener(move |this, _ev, _w, cx| {
                            if this.undo_cursor != i {
                                this.undo_cursor = i;
                                cx.notify();
                            }
                        })),
                );
            }
            col = col.child(list);
        }
        col = col.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1())
                .child(
                    div()
                        .id("undo-selector-close")
                        .flex_none()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(th.text)
                        .child(t(locale, "common.close"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.undo_selector_open = false;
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

    pub fn undoable_openers(&self) -> Vec<(String, String, Vec<UploadedFile>)> {
        let mut out: Vec<(String, String, Vec<UploadedFile>)> = Vec::new();
        let Some(turns) = self.view.get("turns").and_then(Value::as_array) else {
            return out;
        };
        for turn in turns.iter().rev() {
            if let Ok(Some(opener)) = conversation::undoable_opener(turn.clone()) {
                let turn_id = turn
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if turn_id.is_empty() {
                    continue;
                }
                let text = opener
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let attachments = opener
                    .get("attachments")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|att| {
                                let origin = att.get("origin")?;
                                if origin.get("kind").and_then(Value::as_str) != Some("file") {
                                    return None;
                                }
                                Some(UploadedFile {
                                    origin: self.transcript_media_origin(),
                                    id: origin
                                        .get("file_id")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string(),
                                    name: origin
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or("附件")
                                        .to_string(),
                                    media_type: origin
                                        .get("media_type")
                                        .and_then(Value::as_str)
                                        .unwrap_or("application/octet-stream")
                                        .to_string(),
                                    size: origin.get("size").and_then(Value::as_i64).unwrap_or(0),
                                })
                            })
                            .filter(|f| !f.id.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                out.push((turn_id, text, attachments));
            }
        }
        out
    }
}
