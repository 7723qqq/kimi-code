//! Port of `packages/app-components/src/chat/QuestionNotificationCard.vue` (51 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use crate::packages::app_components::src::chat::AskAnswerReceipt::AnswerReceiptRow;
use crate::packages::app_core::src::client::task_notification::notification_status;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/QuestionNotificationCard.vue";
pub const TS_LINES: usize = 51;

pub const TS_FUNCTIONS: &[&str] = &["state", "rows", "answerText", "historyKey"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub notification: Value,
    pub detailKey: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionNotificationState {
    Answered,
    Dismissed,
    Cancelled,
}

impl QuestionNotificationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Dismissed => "dismissed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn disclosure_status(self) -> &'static str {
        if self == Self::Cancelled {
            "cancelled"
        } else {
            "ok"
        }
    }
}

pub fn history_key(detail_key: &str) -> String {
    format!("notification:question:{detail_key}:open")
}

pub fn question_notification_card_el(
    state: QuestionNotificationState,
    summary: &str,
    th: Theme,
) -> Div {
    let color = if state == QuestionNotificationState::Cancelled { th.faint } else { th.text };
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().flex_none().text_color(th.faint).child(state.as_str()))
        .child(div().flex_1().min_w_0().truncate().text_color(color).child(summary.to_string()))
}

pub fn question_state(
    notification_type: &str,
    answers: &BTreeMap<String, Value>,
) -> QuestionNotificationState {
    if notification_status(notification_type) == "killed" {
        return QuestionNotificationState::Cancelled;
    }
    if !answers.is_empty() {
        QuestionNotificationState::Answered
    } else {
        QuestionNotificationState::Dismissed
    }
}

pub fn answer_text(value: &Value) -> String {
    if value.as_bool() == Some(true) {
        return tr_en("tools.ask.answered");
    }
    let text = value.as_str().unwrap_or("");
    if text.trim().is_empty() {
        tr_en("tools.ask.unanswered")
    } else {
        text.to_string()
    }
}

pub fn answer_rows(answers: &BTreeMap<String, Value>) -> Vec<AnswerReceiptRow> {
    answers
        .iter()
        .map(|(question, value)| AnswerReceiptRow {
            question: question.clone(),
            answer: answer_text(value),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_answered_dismissed_and_cancelled_question_notifications() {
        let mut answers = BTreeMap::new();
        assert_eq!(question_state("task.completed", &answers), QuestionNotificationState::Dismissed);
        assert_eq!(question_state("task.killed", &answers), QuestionNotificationState::Cancelled);
        answers.insert("Proceed?".into(), Value::Bool(true));
        answers.insert("Note?".into(), Value::String("  ".into()));
        assert_eq!(question_state("task.completed", &answers), QuestionNotificationState::Answered);
        let rows = answer_rows(&answers);
        assert_eq!(rows.len(), 2);
        assert_eq!(history_key("d1"), "notification:question:d1:open");
    }
}
