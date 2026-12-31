//! Port of `packages/app-components/src/chat/dock/GoalPanel.vue` (211 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::GOAL_OBJECTIVE_MAX_LENGTH;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/GoalPanel.vue";
pub const TS_LINES: usize = 211;

pub const TS_FUNCTIONS: &[&str] = &[
    "trimmedLength",
    "tooLong",
    "canSave",
    "isEditing",
    "judgeVerifying",
    "judgeRejectedReason",
    "onEditorKeydown",
    "onKeydown",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub goal: Value,
    pub editing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoalJudgeSnapshot {
    pub phase: String,
    pub mode: String,
    pub ok: Option<bool>,
    pub impossible: bool,
    pub path: Option<String>,
    pub reason: Option<String>,
}

pub fn trimmed_length(draft: &str) -> usize {
    draft.trim().encode_utf16().count()
}

pub fn too_long(draft: &str) -> bool {
    trimmed_length(draft) as i64 > GOAL_OBJECTIVE_MAX_LENGTH
}

pub fn can_save(draft: &str, saving: bool) -> bool {
    let len = trimmed_length(draft);
    !saving && len > 0 && (len as i64) <= GOAL_OBJECTIVE_MAX_LENGTH
}

pub fn is_editing(editing: bool, goal_status: &str) -> bool {
    editing && goal_status != "complete"
}

pub fn judge_verifying(judge: Option<&GoalJudgeSnapshot>) -> bool {
    judge.is_some_and(|j| j.phase == "started")
}

pub fn judge_verifying_label(judge: Option<&GoalJudgeSnapshot>) -> String {
    if judge.and_then(|j| j.path.as_deref()) == Some("subagent") {
        tr_en("status.goalJudgeVerifyingSubagent")
    } else {
        tr_en("status.goalJudgeVerifying")
    }
}

pub fn judge_rejected_reason(judge: Option<&GoalJudgeSnapshot>) -> Option<&str> {
    let current = judge?;
    if current.phase != "completed"
        || current.mode != "checkin"
        || current.ok != Some(false)
        || current.impossible
    {
        return None;
    }
    Some(current.reason.as_deref().unwrap_or(""))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalEditorKeyAction {
    None,
    Cancel,
    Save,
}

pub fn key_action(key: &str, shift_key: bool, is_ime: bool) -> GoalEditorKeyAction {
    if is_ime {
        return GoalEditorKeyAction::None;
    }
    if key == "Escape" {
        GoalEditorKeyAction::Cancel
    } else if key == "Enter" && !shift_key {
        GoalEditorKeyAction::Save
    } else {
        GoalEditorKeyAction::None
    }
}

pub fn goal_panel_body_el(
    goal_text: Option<&str>,
    judge_line: Option<(&str, bool)>,
    th: Theme,
) -> Div {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(px(10.))
        .border_1()
        .border_color(th.line)
        .bg(th.sidebar_bg)
        .px(px(10.))
        .py(px(8.));
    if let Some(text) = goal_text {
        col = col.child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.text)
                .child(text.to_string()),
        );
    }
    if let Some((judge_text, rejected)) = judge_line {
        col = col.child(
            div()
                .text_size(px(11.))
                .text_color(if rejected { th.danger } else { th.muted })
                .child(format!("{} {judge_text}", if rejected { "⚠" } else { "◌" })),
        );
    }
    col
}

/// `onEditorKeydown`: handles Escape (cancel) and Cmd/Ctrl+Enter (save).
pub fn cancel() -> GoalEditorKeyAction {
    GoalEditorKeyAction::Cancel
}

pub fn save() -> GoalEditorKeyAction {
    GoalEditorKeyAction::Save
}

pub fn on_editor_keydown(key: &str, cmd_or_ctrl: bool) -> &'static str {
    if key == "Escape" {
        "cancel"
    } else if cmd_or_ctrl && key == "Enter" {
        "save"
    } else {
        "none"
    }
}

/// `onKeydown`: handles Escape dismissal on the goal panel container.
pub fn on_keydown(key: &str) -> &'static str {
    if key == "Escape" { "close" } else { "none" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_goal_draft_judge_state_and_keys() {
        assert!(!can_save("   ", false));
        assert!(can_save("Ship feature", false));
        assert!(!can_save("Ship feature", true));
        let over = "a".repeat((GOAL_OBJECTIVE_MAX_LENGTH + 1) as usize);
        assert!(too_long(&over));
        assert!(!can_save(&over, false));
        assert!(!is_editing(true, "complete"));
        assert!(is_editing(true, "active"));

        let rejected = GoalJudgeSnapshot {
            phase: "completed".into(),
            mode: "checkin".into(),
            ok: Some(false),
            impossible: false,
            path: None,
            reason: Some("tests failing".into()),
        };
        assert_eq!(judge_rejected_reason(Some(&rejected)), Some("tests failing"));
        assert_eq!(key_action("Escape", false, true), GoalEditorKeyAction::None);
        assert_eq!(key_action("Escape", false, false), GoalEditorKeyAction::Cancel);
        assert_eq!(key_action("Enter", false, false), GoalEditorKeyAction::Save);
        assert_eq!(key_action("Enter", true, false), GoalEditorKeyAction::None);
    }
}
