//! Prompt optimization review dialog (renderer/composer/PromptOptimizeDialog.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::packages::app_core::src::api::daemon::http::HttpCancellation;

#[derive(Default)]
pub struct PromptOptimizeState {
    pub open: bool,
    pub phase: String,
    pub session_id: String,
    pub original: String,
    pub rewritten: String,
    seq: u64,
    draft_snapshot: String,
    cancellation: Option<HttpCancellation>,
}

impl PromptOptimizeState {
    pub fn start(
        &mut self,
        session_id: String,
        original: String,
        draft_snapshot: String,
        recent_turns: Vec<String>,
        timeout_ms: Option<u64>,
    ) -> UiCmd {
        let _ = self.invalidate();
        let cancellation = HttpCancellation::default();
        self.open = true;
        self.phase = "running".to_string();
        self.session_id = session_id.clone();
        self.original = original.clone();
        self.draft_snapshot = draft_snapshot;
        self.rewritten.clear();
        self.cancellation = Some(cancellation.clone());
        UiCmd::OptimizePrompt {
            session_id,
            seq: self.seq,
            text: original,
            recent_turns,
            timeout_ms,
            cancellation,
        }
    }

    pub fn invalidate(&mut self) -> Option<UiCmd> {
        let command = self.cancellation.take().map(|cancellation| {
            cancellation.cancel();
            UiCmd::CancelOptimizePrompt(self.session_id.clone(), self.seq)
        });
        self.seq = self.seq.wrapping_add(1);
        self.open = false;
        self.phase.clear();
        command
    }

    pub fn invalid_for_session(&self, selected: Option<&str>) -> bool {
        self.open && (selected != Some(self.session_id.as_str()) || self.is_cancelled())
    }

    fn is_cancelled(&self) -> bool {
        self.cancellation.as_ref().is_none_or(HttpCancellation::is_cancelled)
    }

    pub fn receive(
        &mut self,
        selected: Option<&str>,
        seq: u64,
        session_id: &str,
        result: Result<String, String>,
    ) -> bool {
        if !self.open
            || self.phase != "running"
            || self.seq != seq
            || self.session_id != session_id
            || selected != Some(session_id)
            || self.is_cancelled()
        {
            return false;
        }
        match result {
            Ok(text) => {
                self.rewritten = text;
                self.phase = "review".to_string();
            }
            Err(message) => {
                let lower = message.to_lowercase();
                let timeout_code = crate::packages::app_core::src::api::errors::PROMPT_OPTIMIZER_TIMEOUT_CODE;
                if lower.contains("timeout")
                    || lower.contains("timed out")
                    || message.contains("超时")
                    || message.contains(&format!("api code {timeout_code}:"))
                {
                    self.phase = "timeout".to_string();
                } else {
                    let _ = self.invalidate();
                }
            }
        }
        true
    }

    pub fn accept(
        &mut self,
        selected: Option<&str>,
        draft: &str,
        pending_draft: Option<&str>,
        clearing_draft: bool,
    ) -> Option<String> {
        let accepted = self.open
            && self.phase == "review"
            && selected == Some(self.session_id.as_str())
            && draft == self.draft_snapshot
            && !clearing_draft
            && pending_draft.is_none_or(|pending| pending == self.draft_snapshot)
            && !self.is_cancelled();
        let rewritten = accepted.then(|| self.rewritten.clone());
        let _ = self.invalidate();
        rewritten
    }
}

impl Drop for PromptOptimizeState {
    fn drop(&mut self) {
        let _ = self.invalidate();
    }
}

impl Desktop {
    pub fn cancel_prompt_optimization(&mut self) {
        if let Some(command) = self.prompt_optimize.invalidate() {
            let _ = self.cmd_tx.send(command);
        }
    }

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
            .border(px(1.))
            .border_color(if primary { th.accent } else { th.line })
            .when(primary, |d| d.bg(th.accent))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(if primary { th.send_icon } else { th.text })
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, window, cx| {
                    this.optimize_dialog_action(action, window, cx);
                }),
            )
            .into_any_element()
    }

    pub fn optimize_dialog_action(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale();
        match action {
            "accept" => {
                let draft = self.input.read(cx).value().to_string();
                let pending_draft = self.input_refill_pending.as_deref().or_else(|| {
                    self.input_paste_rewrite_pending.as_ref().map(|(text, _)| text.as_str())
                });
                if let Some(text) = self.prompt_optimize.accept(
                    self.selected.as_deref(), &draft, pending_draft, self.clear_input_pending,
                ) {
                    self.input_refill_pending = None;
                    self.input_paste_rewrite_pending = None;
                    self.has_input_text = !text.is_empty();
                    let input = self.input.clone();
                    input.update(cx, |state, cx| {
                        state.set_value(&text, window, cx);
                    });
                    self.status = t(locale, "commands.optimize.done").to_string();
                }
            }
            "discard" | "cancel" => {
                self.cancel_prompt_optimization();
                if action == "cancel" {
                    self.status = t(locale, "commands.optimize.cancelled").to_string();
                }
            }
            "retry" => {
                if !self.prompt_optimize.open
                    || self.prompt_optimize.phase != "timeout"
                    || self.prompt_optimize.invalid_for_session(self.selected.as_deref())
                {
                    self.cancel_prompt_optimization();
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
                let command = self.prompt_optimize.start(
                    self.prompt_optimize.session_id.clone(),
                    self.prompt_optimize.original.clone(),
                    self.prompt_optimize.draft_snapshot.clone(),
                    recent,
                    Some(300_000),
                );
                self.status = t(locale, "commands.optimize.running").to_string();
                if self.cmd_tx.send(command).is_err() {
                    self.cancel_prompt_optimization();
                    self.status = t(locale, "commands.optimize.noComposer").to_string();
                }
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
                    .border(px(1.))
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
        if !self.prompt_optimize.open {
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
        match self.prompt_optimize.phase.as_str() {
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
                        .child(self.opt_text_pane(t(locale, "commands.optimize.reviewOriginal"), &self.prompt_optimize.original, th))
                        .child(self.opt_text_pane(t(locale, "commands.optimize.reviewRewritten"), &self.prompt_optimize.rewritten, th)),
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
                .border(px(1.))
                .border_color(th.line)
                .bg(th.bg)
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

fn on_close(phase: &str) -> &'static str {
    if phase == "running" { "cancel" } else { "discard" }
}

#[cfg(test)]
mod prompt_optimize_state_tests {
    use super::*;

    fn review() -> PromptOptimizeState {
        let mut state = PromptOptimizeState::default();
        let command = state.start("s1".into(), "draft".into(), " draft ".into(), vec![], None);
        let UiCmd::OptimizePrompt { seq, .. } = command else { panic!("expected optimization"); };
        assert!(state.receive(Some("s1"), seq, "s1", Ok("rewritten".into())));
        state
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_accept_requires_origin_session_and_unchanged_draft() {
        assert_eq!(review().accept(Some("s1"), " draft ", None, false).as_deref(), Some("rewritten"));
        assert!(review().accept(Some("s2"), " draft ", None, false).is_none());
        assert!(review().accept(None, " draft ", None, false).is_none());
        assert!(review().accept(Some("s1"), "new draft", None, false).is_none());
        assert!(review().accept(Some("s1"), " draft ", Some("queued edit"), false).is_none());
        assert_eq!(review().accept(Some("s1"), " draft ", Some(" draft "), false).as_deref(), Some("rewritten"));
        assert!(review().accept(Some("s1"), " draft ", None, true).is_none());
        let mut cancelled = review();
        let cancellation = cancelled.cancellation.as_ref().unwrap().clone();
        let _ = cancelled.invalidate();
        assert!(cancellation.is_cancelled());
        assert!(cancelled.accept(Some("s1"), " draft ", None, false).is_none());
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_replaced_and_cross_session_results_cannot_change_review() {
        let mut state = PromptOptimizeState::default();
        let first = state.start("s1".into(), "draft".into(), "draft".into(), vec![], None);
        let UiCmd::OptimizePrompt { seq: first_seq, cancellation, .. } = first else { panic!("expected optimization"); };
        let second = state.start("s1".into(), "draft".into(), "draft".into(), vec![], Some(300_000));
        let UiCmd::OptimizePrompt { seq: second_seq, .. } = second else { panic!("expected optimization"); };
        assert!(second_seq > first_seq);
        assert!(cancellation.is_cancelled());
        assert!(!state.receive(Some("s1"), first_seq, "s1", Ok("old success".into())));
        assert!(!state.receive(Some("s1"), first_seq, "s1", Err("old failure".into())));
        assert!(!state.receive(Some("s2"), second_seq, "s1", Ok("wrong session".into())));
        assert!(!state.receive(Some("s1"), second_seq, "s2", Err("wrong origin".into())));
        assert_eq!(state.phase, "running");
        assert!(state.receive(Some("s1"), second_seq, "s1", Ok("current result".into())));
        assert!(!state.receive(Some("s1"), second_seq, "s1", Err("duplicate late failure".into())));
        assert_eq!(state.phase, "review");
        assert_eq!(state.rewritten, "current result");
        assert!(state.invalid_for_session(Some("s2")));
        let _ = state.invalidate();
        assert!(!state.receive(Some("s1"), second_seq, "s1", Ok("returned to origin".into())));
    }
}
