//! Port of packages/app-components/src/chat/tool-calls/askUserToolParse.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AskOption {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AskQuestion {
    pub question: String,
    pub header: String,
    pub options: Vec<AskOption>,
    pub multi_select: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AskOutput {
    pub recognized: bool,
    pub answers: BTreeMap<String, AskAnswerValue>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskAnswerValue {
    Text(String),
    True,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedAnswer {
    pub selected: BTreeSet<usize>,
    pub other_text: String,
    pub indeterminate: bool,
}

pub fn parse_ask_background(arg: &str) -> bool {
    if arg.is_empty() {
        return false;
    }
    serde_json::from_str::<Value>(arg)
        .ok()
        .and_then(|v| v.get("background").and_then(Value::as_bool))
        .unwrap_or(false)
}

pub fn parse_ask_input(arg: &str) -> Vec<AskQuestion> {
    if arg.is_empty() {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_str::<Value>(arg) else { return Vec::new() };
    let Some(raw) = value.get("questions").and_then(Value::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    for question in raw {
        let Some(qr) = question.as_object() else { continue };
        let options = qr
            .get("options")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|option| {
                        let obj = option.as_object();
                        AskOption {
                            label: obj
                                .and_then(|o| o.get("label"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            description: obj
                                .and_then(|o| o.get("description"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(AskQuestion {
            question: qr.get("question").and_then(Value::as_str).unwrap_or("").to_string(),
            header: qr.get("header").and_then(Value::as_str).unwrap_or("").to_string(),
            options,
            multi_select: qr.get("multi_select").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    out
}

pub fn parse_ask_output(output: Option<&[String]>) -> AskOutput {
    let Some(line) = output.and_then(|lines| lines.first()) else { return AskOutput::default() };
    let Ok(value) = serde_json::from_str::<Value>(line) else { return AskOutput::default() };
    let Some(obj) = value.as_object() else { return AskOutput::default() };
    let Some(raw) = obj.get("answers").and_then(Value::as_object) else { return AskOutput::default() };
    let mut answers = BTreeMap::new();
    for (key, value) in raw {
        if let Some(text) = value.as_str() {
            answers.insert(key.clone(), AskAnswerValue::Text(text.to_string()));
        } else if value.as_bool() == Some(true) {
            answers.insert(key.clone(), AskAnswerValue::True);
        }
    }
    AskOutput {
        recognized: true,
        answers,
        note: obj.get("note").and_then(Value::as_str).unwrap_or("").to_string(),
    }
}

pub fn answer_for<'a>(answers: &'a BTreeMap<String, AskAnswerValue>, question_text: &str, index: usize) -> Option<&'a AskAnswerValue> {
    answers.get(question_text).or_else(|| answers.get(&format!("q_{}", index)))
}

pub fn resolve_answer(value: Option<&AskAnswerValue>, options: &[AskOption]) -> ResolvedAnswer {
    let Some(value) = value else { return ResolvedAnswer::default() };
    match value {
        AskAnswerValue::True => ResolvedAnswer { indeterminate: true, ..Default::default() },
        AskAnswerValue::Text(text) => {
            let mut index_by_label: BTreeMap<&str, usize> = BTreeMap::new();
            for (i, option) in options.iter().enumerate() {
                if !option.label.is_empty() && !index_by_label.contains_key(option.label.as_str()) {
                    index_by_label.insert(option.label.as_str(), i);
                }
            }
            if let Some(index) = index_by_label.get(text.as_str()) {
                let mut selected = BTreeSet::new();
                selected.insert(*index);
                return ResolvedAnswer { selected, other_text: String::new(), indeterminate: false };
            }
            let mut selected = BTreeSet::new();
            let mut others = Vec::new();
            for raw_seg in text.split(',') {
                let seg = raw_seg.trim();
                if let Some(index) = index_by_label.get(seg) {
                    selected.insert(*index);
                    continue;
                }
                if let Some(index) = parse_option_id(seg) {
                    selected.insert(index);
                } else if !seg.is_empty() {
                    others.push(seg.to_string());
                }
            }
            ResolvedAnswer { selected, other_text: others.join(", "), indeterminate: false }
        }
    }
}

fn parse_option_id(seg: &str) -> Option<usize> {
    let rest = seg.strip_prefix("opt_")?;
    let (_, number) = rest.split_once('_')?;
    number.parse::<usize>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_questions_and_answers() {
        assert!(parse_ask_background(r#"{"background":true}"#));
        assert!(!parse_ask_background("bad"));
        let input = r#"{"questions":[{"question":"Pick?","header":"H","multi_select":true,"options":[{"label":"A","description":"a"},{"label":"B"}]}]}"#;
        let questions = parse_ask_input(input);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].options[1].label, "B");
        assert!(questions[0].multi_select);

        let lines = vec![r#"{"answers":{"Pick?":"A, opt_0_1, other"},"note":"ok"}"#.to_string()];
        let output = parse_ask_output(Some(&lines));
        assert!(output.recognized);
        assert_eq!(output.note, "ok");
        let value = answer_for(&output.answers, "Pick?", 0).unwrap();
        let options = vec![AskOption { label: "A".into(), description: String::new() }, AskOption { label: "B".into(), description: String::new() }];
        let resolved = resolve_answer(Some(value), &options);
        assert_eq!(resolved.selected.into_iter().collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(resolved.other_text, "other");
        assert!(resolve_answer(Some(&AskAnswerValue::True), &options).indeterminate);
    }
}