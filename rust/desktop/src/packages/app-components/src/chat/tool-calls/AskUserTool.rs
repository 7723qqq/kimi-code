//! Port of `packages/app-components/src/chat/tool-calls/AskUserTool.vue` (176 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::tool_calls::ask_user_tool_parse::{
    answer_for, parse_ask_background, parse_ask_input, parse_ask_output, resolve_answer,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/AskUserTool.vue";
pub const TS_LINES: usize = 176;

pub const TS_FUNCTIONS: &[&str] = &[
    "clip",
    "backgroundLaunch",
    "questionSummary",
    "chip",
    "canExpand",
    "answerRows",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SUMMARY_MAX: usize = 80;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tool: Value,
    pub mobile: bool,
}

pub fn clip(s: &str, max: usize) -> String {
    let trimmed = s.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > max && max > 0 {
        let mut out: String = chars[..max - 1].iter().collect();
        out.push('…');
        out
    } else {
        trimmed.to_string()
    }
}

pub fn background_launch(tool: &ToolCall, recognized: bool) -> bool {
    tool.status != "error" && !recognized && parse_ask_background(&tool.arg)
}

pub fn question_summary(tool: &ToolCall) -> String {
    let questions = parse_ask_input(&tool.arg);
    let first = questions.first().map(|q| q.question.as_str()).unwrap_or("");
    let base = clip(first, SUMMARY_MAX);
    if questions.len() <= 1 {
        base
    } else {
        format!(
            "{base}  {}",
            tr_en("tools.ask.more").replace("{count}", &(questions.len() - 1).to_string())
        )
    }
}

pub fn can_expand(tool: &ToolCall) -> bool {
    let questions = parse_ask_input(&tool.arg);
    let output = parse_ask_output(Some(&tool.output));
    let is_dismissed =
        output.recognized && output.answers.is_empty() && !output.note.is_empty();
    let has_output = !tool.output.is_empty();
    if background_launch(tool, output.recognized) {
        !questions.is_empty() || has_output
    } else {
        (output.recognized && (!questions.is_empty() || is_dismissed)) || has_output
    }
}

pub fn resolved_answer_count(tool: &ToolCall) -> usize {
    let questions = parse_ask_input(&tool.arg);
    let output = parse_ask_output(Some(&tool.output));
    questions
        .iter()
        .enumerate()
        .filter(|(idx, q)| {
            let ans = answer_for(&output.answers, &q.question, *idx);
            let res = resolve_answer(ans, &q.options);
            !res.selected.is_empty() || !res.other_text.is_empty() || res.indeterminate
        })
        .count()
}

use crate::packages::app_components::src::chat::tool_calls::ask_user_tool_parse::{
    AskQuestion, ResolvedAnswer,
};
use crate::packages::app_components::src::chat::tool_calls::useToolCard::{
    set_history_state_bool, use_history_state_bool,
};
use crate::packages::app_core::src::lib::tool_text::toolLabel;
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskReceiptRow {
    pub question: AskQuestion,
    pub selected: Vec<(String, usize)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskAnswerRow {
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskUserToolState {
    pub tool: ToolCall,
    pub mobile: bool,
    pub locale: Locale,
    pub open: bool,
}

impl AskUserToolState {
    pub fn new(tool: ToolCall, mobile: bool, locale: Locale) -> Self {
        let expandable = can_expand(&tool);
        let recognized = parse_ask_output(Some(&tool.output)).recognized;
        let background = background_launch(&tool, recognized);
        let key = format!("tool:{}:open", tool.id);
        let open = use_history_state_bool(&key, !background && expandable);
        Self { tool, mobile, locale, open }
    }

    pub fn sync_props(&mut self, tool: ToolCall, mobile: bool) {
        let previous_expand = can_expand(&self.tool);
        let previous_id = self.tool.id.clone();
        self.tool = tool;
        self.mobile = mobile;
        if previous_id != self.tool.id {
            let recognized = parse_ask_output(Some(&self.tool.output)).recognized;
            let background = background_launch(&self.tool, recognized);
            self.open = use_history_state_bool(
                &format!("tool:{}:open", self.tool.id),
                !background && can_expand(&self.tool),
            );
        }
        let now_expand = can_expand(&self.tool);
        let recognized = parse_ask_output(Some(&self.tool.output)).recognized;
        let background = background_launch(&self.tool, recognized);
        if !background && now_expand && !previous_expand {
            self.set_open(true);
        }
    }

    pub fn questions(&self) -> Vec<AskQuestion> {
        parse_ask_input(&self.tool.arg)
    }

    pub fn output(&self) -> crate::packages::app_components::src::chat::tool_calls::ask_user_tool_parse::AskOutput {
        parse_ask_output(Some(&self.tool.output))
    }

    pub fn recognized(&self) -> bool {
        self.output().recognized
    }

    pub fn is_dismissed(&self) -> bool {
        let output = self.output();
        output.recognized && output.answers.is_empty() && !output.note.is_empty()
    }

    fn resolved(&self) -> Vec<ResolvedAnswer> {
        let output = self.output();
        let questions = self.questions();
        questions
            .iter()
            .enumerate()
            .map(|(index, question)| {
                let value = answer_for(&output.answers, &question.question, index);
                resolve_answer(value, &question.options)
            })
            .collect()
    }

    pub fn is_selected(&self, question_index: usize, option_index: usize) -> bool {
        self.resolved()
            .get(question_index)
            .is_some_and(|answer| answer.selected.contains(&option_index))
    }

    pub fn other_text(&self, question_index: usize) -> String {
        self.resolved()
            .get(question_index)
            .map(|answer| answer.other_text.clone())
            .unwrap_or_default()
    }

    pub fn is_indeterminate(&self, question_index: usize) -> bool {
        self.resolved()
            .get(question_index)
            .is_some_and(|answer| answer.indeterminate)
    }

    pub fn status(&self) -> &str {
        self.tool.status.as_str()
    }

    pub fn background_launch(&self) -> bool {
        background_launch(&self.tool, self.recognized())
    }

    pub fn receipt_rows(&self) -> Vec<AskReceiptRow> {
        let resolved = self.resolved();
        self.questions()
            .into_iter()
            .enumerate()
            .map(|(question_index, question)| {
                let selected = question
                    .options
                    .iter()
                    .enumerate()
                    .filter(|(option_index, _)| {
                        resolved
                            .get(question_index)
                            .is_some_and(|answer| answer.selected.contains(option_index))
                    })
                    .map(|(option_index, option)| (option.label.clone(), option_index))
                    .collect();
                AskReceiptRow { question, selected }
            })
            .collect()
    }

    pub fn flat_text(&self) -> String {
        let first = self
            .questions()
            .first()
            .map(|question| question.question.clone())
            .unwrap_or_default();
        let note = t(self.locale, "tools.ask.unanswered").to_string();
        if first.is_empty() {
            note
        } else {
            format!("{first} —— {note}")
        }
    }

    fn join_list(&self, parts: &[String]) -> String {
        match parts.len() {
            0 => String::new(),
            1 => parts[0].clone(),
            _ => {
                let head = parts[..parts.len() - 1].join(", ");
                let last = &parts[parts.len() - 1];
                if self.locale == Locale::Zh {
                    format!("{head}和{last}")
                } else {
                    format!("{head} and {last}")
                }
            }
        }
    }

    pub fn answer_text(&self, question_index: usize) -> String {
        let rows = self.receipt_rows();
        let Some(row) = rows.get(question_index) else {
            return String::new();
        };
        let mut parts: Vec<String> = row
            .selected
            .iter()
            .map(|(label, _)| label.clone())
            .collect();
        let other = self.other_text(question_index);
        if !other.is_empty() {
            parts.push(other);
        }
        if !parts.is_empty() {
            return self.join_list(&parts);
        }
        if self.is_indeterminate(question_index) {
            t(self.locale, "tools.ask.answered").to_string()
        } else {
            t(self.locale, "tools.ask.unanswered").to_string()
        }
    }

    pub fn answer_rows(&self) -> Vec<AskAnswerRow> {
        self.receipt_rows()
            .iter()
            .enumerate()
            .map(|(index, row)| AskAnswerRow {
                question: row.question.question.clone(),
                answer: self.answer_text(index),
            })
            .collect()
    }

    pub fn question_summary(&self) -> String {
        question_summary(&self.tool)
    }

    pub fn summary(&self) -> String {
        if !self.recognized() {
            return if self.background_launch() {
                self.question_summary()
            } else {
                clip(self.tool.output.first().map(String::as_str).unwrap_or(""), SUMMARY_MAX)
            };
        }
        if self.is_dismissed() {
            return t(self.locale, "tools.ask.dismissed").to_string();
        }
        self.question_summary()
    }

    pub fn chip(&self) -> String {
        if self.background_launch() {
            return t(self.locale, "tools.ask.waiting").to_string();
        }
        let recognized = self.recognized();
        if !recognized {
            return String::new();
        }
        if self.is_dismissed() {
            return t(self.locale, "tools.ask.dismissed").to_string();
        }
        let selected_count = self
            .resolved()
            .iter()
            .filter(|answer| !answer.selected.is_empty() || !answer.other_text.is_empty() || answer.indeterminate)
            .count();
        if selected_count == 0 {
            return String::new();
        }
        if selected_count == 1 {
            t(self.locale, "tools.ask.answer").replace("{count}", "1")
        } else {
            t(self.locale, "tools.ask.answers")
                .replace("{count}", &selected_count.to_string())
        }
    }

    pub fn has_output(&self) -> bool {
        !self.tool.output.is_empty()
    }

    pub fn can_expand(&self) -> bool {
        can_expand(&self.tool)
    }

    pub fn label(&self) -> String {
        let translator = |key: &str, _params: Option<&serde_json::Map<String, Value>>| {
            t(self.locale, key).to_string()
        };
        toolLabel(&translator, &self.tool.name, None)
    }

    pub fn set_open(&mut self, value: bool) {
        self.open = value;
        set_history_state_bool(&format!("tool:{}:open", self.tool.id), value);
    }

    pub fn toggle(&mut self) -> bool {
        if !self.can_expand() {
            return false;
        }
        self.set_open(!self.open);
        true
    }
}

pub fn ask_user_tool_el(
    tool: &ToolCall,
    open: bool,
    locale: Locale,
    th: Theme,
    toggle_btn: Option<AnyElement>,
) -> Div {
    let summary = question_summary(tool);
    let answered = resolved_answer_count(tool);
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(if background_launch(tool, !tool.output.is_empty()) { t(locale, "tools.ask.background").to_string() } else { tool.name.clone() }));
    if !summary.is_empty() {
        head = head.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(th.muted).child(summary));
    }
    if answered > 0 {
        head = head.child(div().flex_none().text_size(px(11.)).text_color(th.accent).child(format!("{answered}")));
    }
    if let Some(btn) = toggle_btn {
        head = head.child(btn);
    }
    let mut root = div().flex().flex_col().gap(px(4.)).child(head);
    if open && can_expand(tool) && !tool.output.is_empty() {
        root = root.child(super::OutputPanel::output_panel_el(&tool.output, "", th));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn clips_summaries_and_detects_background_launch() {
        assert_eq!(clip("  short  ", 10), "short");
        assert_eq!(clip("abcdefghij", 5), "abcd…");

        let mut tool = ToolCall::default();
        tool.status = "running".into();
        tool.arg = r#"{"background":true,"questions":[{"question":"Continue?"}]}"#.into();
        assert!(background_launch(&tool, false));
        assert!(!background_launch(&tool, true));
        assert!(can_expand(&tool));
        assert_eq!(question_summary(&tool), "Continue?");
    }
}
