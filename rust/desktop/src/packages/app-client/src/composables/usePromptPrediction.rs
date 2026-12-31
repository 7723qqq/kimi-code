//! Port of `packages/app-client/src/composables/usePromptPrediction.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePromptPrediction.ts";
pub const TS_LINES: usize = 102;

pub const TS_FUNCTIONS: &[&str] = &["usePromptPrediction"];

pub fn create_shared_prompt_prediction(gate: PromptPredictionGate) -> bool {
    can_use_prompt_prediction(&gate)
}

pub fn observe_prompt_prediction(
    active: Option<&PendingPrediction>,
    gate: &PromptPredictionGate,
    has_empty_input: bool,
) -> Option<PendingPrediction> {
    prompt_prediction_pending(active, gate, has_empty_input)
}

pub fn use_prompt_prediction(
    suggestion_session_id: Option<&str>,
    gate_for_session: impl Fn(&str) -> bool,
) -> Option<String> {
    prompt_prediction_visible(suggestion_session_id, gate_for_session)
}

pub fn has_empty_prompt_prediction_input(
    editor: Option<(String, usize)>,
    draft_text: &str,
    snapshot: Option<&Value>,
) -> bool {
    if let Some((text, active_attachments)) = editor {
        return text.trim().is_empty() && active_attachments == 0;
    }
    if !draft_text.trim().is_empty() {
        return false;
    }
    match snapshot.and_then(|value| value.get("attachmentOrder")) {
        Some(Value::Array(items)) => items.is_empty(),
        _ => true,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptPredictionGate {
    pub experimental_prompt_prediction: bool,
    pub session_id: String,
    pub active_session_id: Option<String>,
    pub main_view_chat: bool,
    pub session_loading: bool,
    pub document_visible: bool,
    pub plan_mode: bool,
    pub plan_armed: bool,
    pub goal_mode: bool,
    pub has_pending_local_work: bool,
    pub approval_count: usize,
    pub question_count: usize,
}

pub fn can_use_prompt_prediction(gate: &PromptPredictionGate) -> bool {
    gate.experimental_prompt_prediction
        && Some(gate.session_id.as_str()) == gate.active_session_id.as_deref()
        && gate.main_view_chat
        && !gate.session_loading
        && gate.document_visible
        && !gate.plan_mode
        && !gate.plan_armed
        && !gate.goal_mode
        && !gate.has_pending_local_work
        && gate.approval_count == 0
        && gate.question_count == 0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingPrediction {
    pub session_id: String,
    pub parked: bool,
}

pub fn prompt_prediction_pending(
    active: Option<&PendingPrediction>,
    gate: &PromptPredictionGate,
    has_empty_input: bool,
) -> Option<PendingPrediction> {
    let current = active?;
    if Some(current.session_id.as_str()) != Some(current.session_id.as_str()) {
        return None;
    }
    let gate_matches = PromptPredictionGate { session_id: current.session_id.clone(), ..gate.clone() };
    (can_use_prompt_prediction(&gate_matches) && has_empty_input).then(|| current.clone())
}

pub fn prompt_prediction_visible(
    suggestion_session_id: Option<&str>,
    gate_for_session: impl Fn(&str) -> bool,
) -> Option<String> {
    let session_id = suggestion_session_id?;
    gate_for_session(session_id).then(|| session_id.to_string())
}

pub fn prompt_prediction_has_turn(
    target_session_id: Option<&str>,
    active_session_id: Option<&str>,
    has_active_or_suggestion: bool,
    can_attempt: bool,
) -> bool {
    let Some(target) = target_session_id else { return false };
    if Some(target) != active_session_id {
        return false;
    }
    has_active_or_suggestion || can_attempt
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn gate() -> PromptPredictionGate {
        PromptPredictionGate {
            experimental_prompt_prediction: true,
            session_id: "s1".into(),
            active_session_id: Some("s1".into()),
            main_view_chat: true,
            session_loading: false,
            document_visible: true,
            plan_mode: false,
            plan_armed: false,
            goal_mode: false,
            has_pending_local_work: false,
            approval_count: 0,
            question_count: 0,
        }
    }

    #[core::prelude::v1::test]
    fn checks_empty_input_from_editor_draft_and_snapshot() {
        assert!(has_empty_prompt_prediction_input(Some(("  ".into(), 0)), "ignored", None));
        assert!(!has_empty_prompt_prediction_input(Some(("hi".into(), 0)), "", None));
        assert!(!has_empty_prompt_prediction_input(Some(("".into(), 2)), "", None));
        assert!(!has_empty_prompt_prediction_input(None, "draft", None));
        assert!(has_empty_prompt_prediction_input(None, "", Some(&json!({}))));
        assert!(has_empty_prompt_prediction_input(None, "", Some(&json!({"attachmentOrder": []}))));
        assert!(!has_empty_prompt_prediction_input(None, "", Some(&json!({"attachmentOrder": ["a"]}))));
    }

    #[core::prelude::v1::test]
    fn gates_prediction_visibility_and_pending_state() {
        assert!(can_use_prompt_prediction(&gate()));
        for mutated in [
            PromptPredictionGate { experimental_prompt_prediction: false, ..gate() },
            PromptPredictionGate { session_id: "s2".into(), ..gate() },
            PromptPredictionGate { main_view_chat: false, ..gate() },
            PromptPredictionGate { session_loading: true, ..gate() },
            PromptPredictionGate { document_visible: false, ..gate() },
            PromptPredictionGate { plan_mode: true, ..gate() },
            PromptPredictionGate { plan_armed: true, ..gate() },
            PromptPredictionGate { goal_mode: true, ..gate() },
            PromptPredictionGate { has_pending_local_work: true, ..gate() },
            PromptPredictionGate { approval_count: 1, ..gate() },
            PromptPredictionGate { question_count: 1, ..gate() },
        ] {
            assert!(!can_use_prompt_prediction(&mutated));
        }

        let active = PendingPrediction { session_id: "s1".into(), parked: true };
        assert_eq!(prompt_prediction_pending(Some(&active), &gate(), true), Some(active.clone()));
        assert_eq!(prompt_prediction_pending(Some(&active), &gate(), false), None);
        assert_eq!(prompt_prediction_pending(None, &gate(), true), None);
        let other = PendingPrediction { session_id: "s2".into(), parked: false };
        assert_eq!(prompt_prediction_pending(Some(&other), &gate(), true), None);

        assert_eq!(prompt_prediction_visible(Some("s1"), |s| s == "s1").as_deref(), Some("s1"));
        assert_eq!(prompt_prediction_visible(Some("s2"), |s| s == "s1"), None);
        assert_eq!(prompt_prediction_visible(None, |_| true), None);
        assert!(prompt_prediction_has_turn(Some("s1"), Some("s1"), false, true));
        assert!(!prompt_prediction_has_turn(Some("s1"), Some("s2"), true, true));
        assert!(!prompt_prediction_has_turn(None, Some("s1"), true, true));
    }
}
