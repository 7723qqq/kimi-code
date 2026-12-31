//! Port of `packages/app-components/src/chat/dock/GoalOptimizeDialog.vue` (355 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::packages::app_core::src::api::daemon::client::{GoalOptimizeAnswer, GoalOptimizeResult};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/GoalOptimizeDialog.vue";
pub const TS_LINES: usize = 355;

pub const GOAL_OPTIMIZE_ERROR_KEYS: &[(i64, &str)] = &[
    (40956, "warnings.goal.optimizeBusy"),
    (40957, "warnings.goal.optimizeDisabled"),
    (40958, "warnings.goal.optimizeEmptyObjective"),
    (40959, "warnings.goal.optimizeInputTooLong"),
    (40960, "warnings.goal.optimizeInvalidOutput"),
    (40961, "warnings.goal.optimizeTimeout"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalOptimizePhase {
    Running,
    Ask,
    Review,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalOptimizeAccepted {
    pub objective: String,
    pub completion_criterion: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GoalOptimizeState {
    pub open: bool,
    pub phase: GoalOptimizePhase,
    pub original_objective: String,
    pub original_criterion: Option<String>,
    pub question: Option<Value>,
    pub answers_draft: BTreeMap<String, Vec<String>>,
    pub other_drafts: BTreeMap<String, String>,
    pub result: Option<GoalOptimizeAccepted>,
    pub error_message: String,
    pub question_seq: u64,
    pub request_seq: u64,
}

impl Default for GoalOptimizeState {
    fn default() -> Self {
        Self {
            open: false,
            phase: GoalOptimizePhase::Running,
            original_objective: String::new(),
            original_criterion: None,
            question: None,
            answers_draft: BTreeMap::new(),
            other_drafts: BTreeMap::new(),
            result: None,
            error_message: String::new(),
            question_seq: 0,
            request_seq: 0,
        }
    }
}

pub fn goal_optimize_error_key(code: i64) -> Option<&'static str> {
    GOAL_OPTIMIZE_ERROR_KEYS
        .iter()
        .find_map(|(c, key)| if *c == code { Some(*key) } else { None })
}

pub fn describe_error(code: Option<i64>, message: &str, locale: Locale) -> String {
    if let Some(c) = code {
        if let Some(key) = goal_optimize_error_key(c) {
            return t(locale, key).to_string();
        }
    }
    t(locale, "status.goalOptimizeFailed").replace("{message}", message)
}

pub fn answer_values(answer: &Value) -> Vec<String> {
    match answer.get("kind").and_then(Value::as_str) {
        Some("single") => answer
            .get("optionId")
            .and_then(Value::as_str)
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
        Some("multi") => answer
            .get("optionIds")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        Some("multiWithOther") => {
            let mut vals: Vec<String> = answer
                .get("optionIds")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let other = answer
                .get("otherText")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if !other.is_empty() {
                vals.push(other.to_string());
            }
            vals
        }
        Some("other") => {
            let text = answer
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![text.to_string()]
            }
        }
        _ => Vec::new(),
    }
}

pub fn to_answers(response: &Value) -> Vec<GoalOptimizeAnswer> {
    let Some(map) = response.get("answers").and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .map(|(question_id, answer)| GoalOptimizeAnswer {
            question_id: question_id.clone(),
            answers: answer_values(answer),
        })
        .collect()
}

pub fn to_ui_question(question_seq: u64, session_id: &str, questions: &[Value]) -> Value {
    let normalized: Vec<Value> = questions
        .iter()
        .map(|entry| {
            let mut obj = serde_json::Map::new();
            if let Some(v) = entry.get("id") {
                obj.insert("id".into(), v.clone());
            }
            if let Some(v) = entry.get("question") {
                obj.insert("question".into(), v.clone());
            }
            if let Some(v) = entry.get("header") {
                obj.insert("header".into(), v.clone());
            }
            if let Some(v) = entry.get("multiSelect") {
                obj.insert("multiSelect".into(), v.clone());
            }
            if let Some(v) = entry.get("allowOther") {
                obj.insert("allowOther".into(), v.clone());
            }
            let opts: Vec<Value> = entry
                .get("options")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|o| {
                            let mut oo = serde_json::Map::new();
                            if let Some(v) = o.get("id") {
                                oo.insert("id".into(), v.clone());
                            }
                            if let Some(v) = o.get("label") {
                                oo.insert("label".into(), v.clone());
                            }
                            if let Some(v) = o.get("description") {
                                oo.insert("description".into(), v.clone());
                            }
                            Value::Object(oo)
                        })
                        .collect()
                })
                .unwrap_or_default();
            obj.insert("options".into(), Value::Array(opts));
            Value::Object(obj)
        })
        .collect();
    json!({
        "questionId": format!("goal-optimize-{question_seq}"),
        "sessionId": session_id,
        "questions": normalized,
    })
}

impl GoalOptimizeState {
    pub fn open_for(&mut self, objective: String, completion_criterion: Option<String>) -> u64 {
        self.open = true;
        self.original_objective = objective;
        self.original_criterion = completion_criterion;
        self.question = None;
        self.result = None;
        self.begin_request()
    }

    pub fn begin_request(&mut self) -> u64 {
        self.request_seq = self.request_seq.wrapping_add(1);
        self.phase = GoalOptimizePhase::Running;
        self.error_message.clear();
        self.answers_draft.clear();
        self.other_drafts.clear();
        self.request_seq
    }

    pub fn close(&mut self) {
        self.request_seq = self.request_seq.wrapping_add(1);
        self.open = false;
        self.phase = GoalOptimizePhase::Running;
        self.question = None;
        self.answers_draft.clear();
        self.other_drafts.clear();
        self.result = None;
        self.error_message.clear();
    }

    pub fn toggle_option(&mut self, question_id: &str, option_id: &str, multi_select: bool) {
        if multi_select {
            let entry = self.answers_draft.entry(question_id.to_string()).or_default();
            if let Some(pos) = entry.iter().position(|x| x == option_id) {
                entry.remove(pos);
            } else {
                entry.push(option_id.to_string());
            }
            if entry.is_empty() {
                self.answers_draft.remove(question_id);
            }
        } else {
            self.answers_draft
                .insert(question_id.to_string(), vec![option_id.to_string()]);
        }
    }

    pub fn is_option_selected(&self, question_id: &str, option_id: &str) -> bool {
        self.answers_draft
            .get(question_id)
            .is_some_and(|vals| vals.iter().any(|x| x == option_id))
    }

    pub fn set_other_text(&mut self, question_id: &str, text: String) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.other_drafts.remove(question_id);
        } else {
            self.other_drafts.insert(question_id.to_string(), trimmed.to_string());
        }
    }

    pub fn other_text(&self, question_id: &str) -> &str {
        self.other_drafts.get(question_id).map(String::as_str).unwrap_or("")
    }

    pub fn has_any_answer(&self) -> bool {
        self.answers_draft.values().any(|vals| !vals.is_empty())
            || self.other_drafts.values().any(|s| !s.trim().is_empty())
    }

    pub fn build_answers_payload(&self) -> Vec<GoalOptimizeAnswer> {
        let mut keys: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for k in self.answers_draft.keys() {
            keys.insert(k.as_str());
        }
        for k in self.other_drafts.keys() {
            keys.insert(k.as_str());
        }
        let mut out = Vec::new();
        for qid in keys {
            let mut vals = self.answers_draft.get(qid).cloned().unwrap_or_default();
            if let Some(other) = self.other_drafts.get(qid).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                vals.push(other.to_string());
            }
            if !vals.is_empty() {
                out.push(GoalOptimizeAnswer {
                    question_id: qid.to_string(),
                    answers: vals,
                });
            }
        }
        out
    }

    pub fn can_dismiss_on_overlay(&self) -> bool {
        self.phase != GoalOptimizePhase::Running
    }

    pub fn apply_no_session(&mut self, seq: u64, locale: Locale) -> bool {
        if !self.open || seq != self.request_seq {
            return false;
        }
        self.phase = GoalOptimizePhase::Error;
        self.error_message = t(locale, "status.goalOptimizeNoSession").to_string();
        true
    }

    pub fn apply_error(&mut self, seq: u64, code: Option<i64>, message: &str, locale: Locale) -> bool {
        if !self.open || seq != self.request_seq {
            return false;
        }
        self.phase = GoalOptimizePhase::Error;
        self.error_message = describe_error(code, message, locale);
        true
    }

    pub fn apply_result(&mut self, seq: u64, session_id: &str, res: GoalOptimizeResult) -> bool {
        if !self.open || seq != self.request_seq {
            return false;
        }
        match res {
            GoalOptimizeResult::Questions(questions) => {
                self.question_seq = self.question_seq.wrapping_add(1);
                self.question = Some(to_ui_question(self.question_seq, session_id, &questions));
                self.result = None;
                self.phase = GoalOptimizePhase::Ask;
            }
            GoalOptimizeResult::Result {
                objective,
                completion_criterion,
            } => {
                self.result = Some(GoalOptimizeAccepted {
                    objective,
                    completion_criterion,
                });
                self.question = None;
                self.phase = GoalOptimizePhase::Review;
            }
        }
        true
    }

    pub fn take_accepted(&self) -> Option<GoalOptimizeAccepted> {
        self.result.clone()
    }
}

pub fn goal_optimize_dialog_el(
    state: &GoalOptimizeState,
    locale: Locale,
    th: Theme,
    question_el: Option<AnyElement>,
    close_button: Option<AnyElement>,
    footer_buttons: Vec<AnyElement>,
) -> Div {
    let mut body = div().flex().flex_col().gap(px(12.)).min_h(px(180.));
    match state.phase {
        GoalOptimizePhase::Running => {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(th.muted)
                    .child(format!("◌ {}", t(locale, "status.goalOptimizeRunning"))),
            );
        }
        GoalOptimizePhase::Ask => {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(locale, "status.goalOptimizeClarify").to_string()),
            );
            if let Some(el) = question_el {
                body = body.child(el);
            }
        }
        GoalOptimizePhase::Review => {
            if let Some(res) = &state.result {
                let original_pane = div()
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
                            .child(t(locale, "status.goalOptimizeReviewOriginal").to_string()),
                    )
                    .child(
                        div()
                            .px(px(12.))
                            .py(px(10.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(th.line)
                            .bg(th.bg)
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(state.original_objective.clone()),
                    );
                let mut opt_pane = div()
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
                            .child(t(locale, "status.goalOptimizeReviewOptimized").to_string()),
                    )
                    .child(
                        div()
                            .px(px(12.))
                            .py(px(10.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(th.accent)
                            .bg(th.bg)
                            .text_size(px(13.))
                            .text_color(th.text)
                            .child(res.objective.clone()),
                    );
                if let Some(criterion) = res.completion_criterion.as_deref() {
                    if !criterion.is_empty() {
                        opt_pane = opt_pane
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(th.muted)
                                    .child(t(locale, "status.goalOptimizeReviewCriterion").to_string()),
                            )
                            .child(
                                div()
                                    .px(px(12.))
                                    .py(px(10.))
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(th.line)
                                    .bg(th.bg)
                                    .text_size(px(13.))
                                    .text_color(th.text)
                                    .child(criterion.to_string()),
                            );
                    }
                }
                body = body
                    .child(div().flex().flex_row().gap(px(12.)).child(original_pane).child(opt_pane))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.muted)
                            .child(t(locale, "status.goalOptimizeReviewHint").to_string()),
                    );
            }
        }
        GoalOptimizePhase::Error => {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(px(13.))
                    .text_color(th.danger)
                    .child(state.error_message.clone()),
            );
        }
    }

    let mut foot = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .px(px(22.))
        .py(px(12.))
        .border_t_1()
        .border_color(th.line);
    for btn in footer_buttons {
        foot = foot.child(btn);
    }

    div()
        .w(px(540.))
        .max_w_full()
        .rounded(px(18.))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(20.))
                .py(px(13.))
                .border_b_1()
                .border_color(th.line)
                .bg(th.bg)
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.text_strong)
                        .child(t(locale, "status.goalOptimizeTitle").to_string()),
                )
                .when_some(close_button, |hdr, btn| hdr.child(btn)),
        )
        .child(div().px(px(22.)).pt(px(18.)).pb(px(14.)).child(body))
        .child(foot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_goal_optimize_error_codes_and_fallback() {
        assert_eq!(
            describe_error(Some(40956), "raw", Locale::En),
            "The goal optimizer is already running. Wait for it to finish, then try again."
        );
        assert_eq!(
            describe_error(Some(40961), "raw", Locale::Zh),
            "目标优化超时，请重试。"
        );
        assert_eq!(
            describe_error(Some(50000), "boom", Locale::En),
            "Goal optimization failed: boom"
        );
        assert_eq!(
            describe_error(None, "net", Locale::Zh),
            "目标优化失败：net"
        );
    }

    #[core::prelude::v1::test]
    fn converts_question_answers_and_guards_stale_responses() {
        let resp = json!({
            "answers": {
                "q1": { "kind": "single", "optionId": "a" },
                "q2": { "kind": "multi", "optionIds": ["x", "y"] },
                "q3": { "kind": "multiWithOther", "optionIds": ["m"], "otherText": "  extra  " },
                "q4": { "kind": "other", "text": "  " }
            }
        });
        let answers = to_answers(&resp);
        assert_eq!(answers.len(), 4);
        assert_eq!(answers.iter().find(|a| a.question_id == "q1").unwrap().answers, vec!["a"]);
        assert_eq!(answers.iter().find(|a| a.question_id == "q2").unwrap().answers, vec!["x", "y"]);
        assert_eq!(answers.iter().find(|a| a.question_id == "q3").unwrap().answers, vec!["m", "extra"]);
        assert!(answers.iter().find(|a| a.question_id == "q4").unwrap().answers.is_empty());

        let mut st = GoalOptimizeState::default();
        let seq1 = st.open_for("Old goal".into(), None);
        assert_eq!(st.phase, GoalOptimizePhase::Running);
        let seq2 = st.begin_request();
        assert!(!st.apply_result(
            seq1,
            "s1",
            GoalOptimizeResult::Result {
                objective: "stale".into(),
                completion_criterion: None,
            }
        ));
        assert!(st.apply_result(
            seq2,
            "s1",
            GoalOptimizeResult::Questions(vec![json!({
                "id": "q1",
                "question": "Which target?",
                "options": [{ "id": "o1", "label": "All" }]
            })])
        ));
        assert_eq!(st.phase, GoalOptimizePhase::Ask);
        assert_eq!(st.question.as_ref().unwrap()["questionId"], "goal-optimize-1");

        let seq3 = st.begin_request();
        assert!(st.apply_result(
            seq3,
            "s1",
            GoalOptimizeResult::Result {
                objective: "Ship full suite".into(),
                completion_criterion: Some("0 failed".into()),
            }
        ));
        assert_eq!(st.phase, GoalOptimizePhase::Review);
        assert_eq!(
            st.take_accepted(),
            Some(GoalOptimizeAccepted {
                objective: "Ship full suite".into(),
                completion_criterion: Some("0 failed".into()),
            })
        );

        let seq4 = st.begin_request();
        st.close();
        assert!(!st.apply_error(seq4, Some(40960), "bad", Locale::En));
        assert!(!st.open);

        st.open_for("Goal".into(), None);
        assert!(!st.can_dismiss_on_overlay());
        st.toggle_option("q1", "a", false);
        st.toggle_option("q1", "b", false);
        assert!(!st.is_option_selected("q1", "a"));
        assert!(st.is_option_selected("q1", "b"));
        st.toggle_option("q2", "x", true);
        st.toggle_option("q2", "y", true);
        st.toggle_option("q2", "x", true);
        assert!(!st.is_option_selected("q2", "x"));
        assert!(st.is_option_selected("q2", "y"));
        assert!(st.has_any_answer());
        let built = st.build_answers_payload();
        assert_eq!(built.len(), 2);
        assert_eq!(built[0].answers, vec!["b"]);
        assert_eq!(built[1].answers, vec!["y"]);

        st.set_other_text("q2", "  custom note  ".into());
        st.set_other_text("q3", "only other".into());
        st.set_other_text("q4", "   ".into());
        let merged = st.build_answers_payload();
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[1].question_id, "q2");
        assert_eq!(merged[1].answers, vec!["y", "custom note"]);
        assert_eq!(merged[2].question_id, "q3");
        assert_eq!(merged[2].answers, vec!["only other"]);
    }
}
