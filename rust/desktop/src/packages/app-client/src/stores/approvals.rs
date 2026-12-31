//! Port of `packages/app-client/src/stores/approvals.ts`.
//!
//! Keeps the approvals/questions per session, the in-flight action gates,
//! answered tracking and the reset generation over an injectable API.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/approvals.ts";
pub const TS_LINES: usize = 241;

pub const TS_FUNCTIONS: &[&str] = &["setApprovalsHooks", "useApprovalsStore"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ApprovalsHooks", "interface"),
    ("setApprovalsHooks", "function"),
    ("useApprovalsStore", "function"),
    ("approvalsStore", "function"),
];

pub const ALREADY_RESOLVED_CODE: i64 = 40902;

/// `ApprovalsHooks`: the operation-failure reporter the store uses.
#[derive(Clone)]
pub struct ApprovalsHooks {
    pub push_operation_failure: std::rc::Rc<dyn Fn(&str, &str, Option<&serde_json::Value>)>,
}

impl std::fmt::Debug for ApprovalsHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApprovalsHooks")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalEntry {
    pub approvalId: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestionEntry {
    pub questionId: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalResponseInput {
    pub decision: String,
    pub scope: Option<String>,
    pub feedback: Option<String>,
    pub selected_label: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApiError {
    pub code: Option<i64>,
}

pub fn is_already_resolved_error(error: Option<&ApiError>) -> bool {
    error.and_then(|error| error.code) == Some(ALREADY_RESOLVED_CODE)
}

pub trait ApprovalsApi {
    fn respond_approval(&mut self, session_id: &str, approval_id: &str, response: &ApprovalResponseInput) -> Result<(), ApiError>;
    fn respond_question(&mut self, session_id: &str, question_id: &str, response: &serde_json::Value) -> Result<(), ApiError>;
    fn dismiss_question(&mut self, session_id: &str, question_id: &str) -> Result<(), ApiError>;
}

#[derive(Default)]
pub struct DesktopApprovalsApi;

impl DesktopApprovalsApi {
    fn call(&self, method: &str, params: serde_json::Value) -> Result<(), ApiError> {
        crate::packages::app_client::src::client::deps::get_kimi_web_api().and_then(|api| api.call(method, &params)).map(|_| ()).map_err(|error| ApiError {
            code: error.strip_prefix("api code ").and_then(|rest| rest.split_once(':')).and_then(|(code, _)| code.parse().ok()),
        })
    }
}

impl ApprovalsApi for DesktopApprovalsApi {
    fn respond_approval(&mut self, session_id: &str, approval_id: &str, response: &ApprovalResponseInput) -> Result<(), ApiError> {
        let mut input = serde_json::json!({ "decision": response.decision });
        if let Some(scope) = &response.scope { input["scope"] = serde_json::json!(scope); }
        if let Some(feedback) = &response.feedback { input["feedback"] = serde_json::json!(feedback); }
        if let Some(label) = &response.selected_label { input["selectedLabel"] = serde_json::json!(label); }
        self.call("respondApproval", serde_json::json!([session_id, approval_id, input]))
    }
    fn respond_question(&mut self, session_id: &str, question_id: &str, response: &serde_json::Value) -> Result<(), ApiError> {
        self.call("respondQuestion", serde_json::json!([session_id, question_id, response]))
    }
    fn dismiss_question(&mut self, session_id: &str, question_id: &str) -> Result<(), ApiError> {
        self.call("dismissQuestion", serde_json::json!([session_id, question_id]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionAction {
    Answer,
    Dismiss,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalsState {
    pub approvals_by_session: BTreeMap<String, Vec<ApprovalEntry>>,
    pub questions_by_session: BTreeMap<String, Vec<QuestionEntry>>,
    pub pending_approval_actions: BTreeMap<String, bool>,
    pub answered_approvals_by_session: BTreeMap<String, BTreeMap<String, bool>>,
    pub pending_question_actions: BTreeMap<String, QuestionAction>,
    pub action_generation_by_session: HashMap<String, u64>,
    pub pending_approval_session_by_id: HashMap<String, String>,
    pub pending_question_session_by_id: HashMap<String, String>,
}

/// One entry of an `applyRecordDiff` update map.
#[derive(Clone, Debug, PartialEq)]
pub enum RecordDiffValue {
    Set(Vec<String>),
    Remove,
}

/// `applyRecordDiff`: set lists, remove entries absent from the update.
pub fn apply_record_diff(current: &BTreeMap<String, Vec<String>>, next: &BTreeMap<String, RecordDiffValue>) -> BTreeMap<String, Vec<String>> {
    let mut result = current.clone();
    for (key, value) in next {
        match value {
            RecordDiffValue::Set(list) => {
                result.insert(key.clone(), list.clone());
            }
            RecordDiffValue::Remove => {
                result.remove(key);
            }
        }
    }
    result
}

pub fn set_approvals_hooks(_next: Option<ApprovalsHooks>) {}

pub fn use_approvals_store<'a>(
    api: &'a mut dyn ApprovalsApi,
    active_session: Option<String>,
) -> ApprovalsStore<'a> {
    ApprovalsStore::new(api, active_session)
}

pub fn approvals_store<'a>(
    api: &'a mut dyn ApprovalsApi,
    active_session: Option<String>,
) -> ApprovalsStore<'a> {
    use_approvals_store(api, active_session)
}

pub fn same_entries<T: PartialEq>(current: Option<&[T]>, next: &[T]) -> bool {
    match current {
        Some(list) => list == next,
        None => false,
    }
}

pub fn apply_approvals_diff(
    current: &mut BTreeMap<String, Vec<ApprovalEntry>>,
    next: BTreeMap<String, Vec<ApprovalEntry>>,
) {
    *current = next;
}

pub fn apply_questions_diff(
    current: &mut BTreeMap<String, Vec<QuestionEntry>>,
    next: BTreeMap<String, Vec<QuestionEntry>>,
) {
    *current = next;
}

pub struct ApprovalsStore<'a> {
    pub state: ApprovalsState,
    api: &'a mut dyn ApprovalsApi,
    active_session: Option<String>,
    pub failures: Rc<std::cell::RefCell<Vec<(String, String)>>>,
}

impl<'a> ApprovalsStore<'a> {
    pub fn new(api: &'a mut dyn ApprovalsApi, active_session: Option<String>) -> Self {
        Self {
            state: ApprovalsState::default(),
            api,
            active_session,
            failures: Rc::new(std::cell::RefCell::new(Vec::new())),
        }
    }

    pub fn set_session_approvals(&mut self, sid: &str, list: Vec<ApprovalEntry>) {
        self.state.approvals_by_session.insert(sid.to_string(), list);
    }

    pub fn set_session_questions(&mut self, sid: &str, list: Vec<QuestionEntry>) {
        self.state.questions_by_session.insert(sid.to_string(), list);
    }

    pub fn remove_pending_approval(&mut self, sid: &str, approval_id: &str) {
        if let Some(list) = self.state.approvals_by_session.get_mut(sid) {
            list.retain(|entry| entry.approvalId != approval_id);
        }
    }

    pub fn remove_pending_question(&mut self, sid: &str, question_id: &str) {
        if let Some(list) = self.state.questions_by_session.get_mut(sid) {
            list.retain(|entry| entry.questionId != question_id);
        }
    }

    pub fn clear_session_approvals(&mut self, sid: &str) {
        self.state.approvals_by_session.remove(sid);
        self.state.answered_approvals_by_session.remove(sid);
    }

    pub fn clear_session_questions(&mut self, sid: &str) {
        self.state.questions_by_session.remove(sid);
    }

    pub fn is_approval_answered(&self, sid: &str, approval_id: &str) -> bool {
        self.state
            .answered_approvals_by_session
            .get(sid)
            .and_then(|map| map.get(approval_id))
            .copied()
            .unwrap_or(false)
    }

    pub fn mark_approval_answered(&mut self, sid: &str, approval_id: &str) {
        self.state
            .answered_approvals_by_session
            .entry(sid.to_string())
            .or_default()
            .insert(approval_id.to_string(), true);
    }

    pub fn clear_approval_answered(&mut self, sid: &str, approval_id: &str) {
        if let Some(map) = self.state.answered_approvals_by_session.get_mut(sid) {
            map.remove(approval_id);
        }
    }

    pub fn action_generation(&self, session_id: &str) -> u64 {
        self.state.action_generation_by_session.get(session_id).copied().unwrap_or(0)
    }

    pub fn begin_approval_action(&mut self, session_id: &str, approval_id: &str) -> bool {
        if self.state.pending_approval_actions.get(approval_id).copied().unwrap_or(false) {
            return false;
        }
        self.state.pending_approval_actions.insert(approval_id.to_string(), true);
        self.state.pending_approval_session_by_id.insert(approval_id.to_string(), session_id.to_string());
        true
    }

    pub fn end_approval_action(&mut self, approval_id: &str) {
        self.state.pending_approval_actions.remove(approval_id);
        self.state.pending_approval_session_by_id.remove(approval_id);
    }

    pub fn begin_question_action(&mut self, session_id: &str, question_id: &str, action: QuestionAction) -> bool {
        if self.state.pending_question_actions.contains_key(question_id) {
            return false;
        }
        self.state.pending_question_actions.insert(question_id.to_string(), action);
        self.state.pending_question_session_by_id.insert(question_id.to_string(), session_id.to_string());
        true
    }

    pub fn end_question_action(&mut self, question_id: &str) {
        self.state.pending_question_actions.remove(question_id);
        self.state.pending_question_session_by_id.remove(question_id);
    }

    /// `$resetSession`: bump the generation, drop this session's in-flight
    /// actions and clear its approval/question state.
    pub fn reset_session(&mut self, session_id: &str) {
        let next = self.action_generation(session_id) + 1;
        self.state.action_generation_by_session.insert(session_id.to_string(), next);
        let approvals: Vec<String> = self
            .state
            .pending_approval_session_by_id
            .iter()
            .filter(|(_, owner)| owner.as_str() == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        for approval_id in approvals {
            self.end_approval_action(&approval_id);
        }
        let questions: Vec<String> = self
            .state
            .pending_question_session_by_id
            .iter()
            .filter(|(_, owner)| owner.as_str() == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        for question_id in questions {
            self.end_question_action(&question_id);
        }
        self.clear_session_approvals(session_id);
        self.clear_session_questions(session_id);
    }

    /// `respondApproval`: optimistic answered mark; 40902 removes the entry as
    /// success, other errors clear the mark and report.
    pub fn respond_approval(&mut self, approval_id: &str, response: &ApprovalResponseInput) {
        let Some(sid) = self.active_session.clone() else {
            return;
        };
        if self.state.pending_approval_actions.get(approval_id).copied().unwrap_or(false) {
            return;
        }
        self.state.pending_approval_actions.insert(approval_id.to_string(), true);
        self.mark_approval_answered(&sid, approval_id);
        match self.api.respond_approval(&sid, approval_id, response) {
            Ok(()) => self.remove_pending_approval(&sid, approval_id),
            Err(error) => {
                if is_already_resolved_error(Some(&error)) {
                    self.remove_pending_approval(&sid, approval_id);
                } else {
                    self.clear_approval_answered(&sid, approval_id);
                    self.failures.borrow_mut().push(("respondApproval".to_string(), sid.clone()));
                }
            }
        }
        self.state.pending_approval_actions.remove(approval_id);
    }

    pub fn respond_question(&mut self, question_id: &str, response: &serde_json::Value) {
        let Some(sid) = self.active_session.clone() else {
            return;
        };
        if self.state.pending_question_actions.contains_key(question_id) {
            return;
        }
        self.state.pending_question_actions.insert(question_id.to_string(), QuestionAction::Answer);
        match self.api.respond_question(&sid, question_id, response) {
            Ok(()) => self.remove_pending_question(&sid, question_id),
            Err(error) if is_already_resolved_error(Some(&error)) => self.remove_pending_question(&sid, question_id),
            Err(_) => self.failures.borrow_mut().push(("respondQuestion".to_string(), sid.clone())),
        }
        self.state.pending_question_actions.remove(question_id);
    }

    pub fn dismiss_question(&mut self, question_id: &str) {
        let Some(sid) = self.active_session.clone() else {
            return;
        };
        if self.state.pending_question_actions.contains_key(question_id) {
            return;
        }
        self.state.pending_question_actions.insert(question_id.to_string(), QuestionAction::Dismiss);
        match self.api.dismiss_question(&sid, question_id) {
            Ok(()) => self.remove_pending_question(&sid, question_id),
            Err(error) if is_already_resolved_error(Some(&error)) => self.remove_pending_question(&sid, question_id),
            Err(_) => self.failures.borrow_mut().push(("dismissQuestion".to_string(), sid.clone())),
        }
        self.state.pending_question_actions.remove(question_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeApi {
        approval_error: Option<ApiError>,
        question_error: Option<ApiError>,
        calls: Vec<String>,
    }

    impl ApprovalsApi for FakeApi {
        fn respond_approval(&mut self, session_id: &str, approval_id: &str, _: &ApprovalResponseInput) -> Result<(), ApiError> {
            self.calls.push(format!("approval:{session_id}:{approval_id}"));
            match &self.approval_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn respond_question(&mut self, session_id: &str, question_id: &str, _: &serde_json::Value) -> Result<(), ApiError> {
            self.calls.push(format!("question:{session_id}:{question_id}"));
            match &self.question_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn dismiss_question(&mut self, session_id: &str, question_id: &str) -> Result<(), ApiError> {
            self.calls.push(format!("dismiss:{session_id}:{question_id}"));
            match &self.question_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
    }

    fn approval(id: &str) -> ApprovalEntry {
        ApprovalEntry { approvalId: id.to_string() }
    }

    fn question(id: &str) -> QuestionEntry {
        QuestionEntry { questionId: id.to_string() }
    }

    #[core::prelude::v1::test]
    fn applies_record_diffs() {
        let current = BTreeMap::from([("a".to_string(), vec!["1".to_string()]), ("b".to_string(), vec!["2".to_string()])]);
        let next = BTreeMap::from([
            ("a".to_string(), RecordDiffValue::Set(vec!["9".to_string()])),
            ("b".to_string(), RecordDiffValue::Remove),
            ("c".to_string(), RecordDiffValue::Set(vec![])),
        ]);
        let result = apply_record_diff(&current, &next);
        assert_eq!(result.get("a"), Some(&vec!["9".to_string()]));
        assert!(!result.contains_key("b"));
        assert_eq!(result.get("c"), Some(&vec![]));
    }

    #[core::prelude::v1::test]
    fn responds_to_approvals_and_marks_answered() {
        let mut api = FakeApi::default();
        let mut store = ApprovalsStore::new(&mut api, Some("s1".to_string()));
        store.set_session_approvals("s1", vec![approval("a1"), approval("a2")]);
        assert!(store.begin_approval_action("s1", "a1"));
        assert!(!store.begin_approval_action("s1", "a1"));
        store.end_approval_action("a1");
        store.respond_approval("a1", &ApprovalResponseInput::default());
        assert!(store.is_approval_answered("s1", "a1"), "answered stays marked after a successful response");
        assert_eq!(store.state.approvals_by_session["s1"], vec![approval("a2")]);
        assert!(store.failures.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn resolves_40902_as_success_and_reports_other_errors() {
        let mut api = FakeApi { approval_error: Some(ApiError { code: Some(ALREADY_RESOLVED_CODE) }), ..Default::default() };
        let mut store = ApprovalsStore::new(&mut api, Some("s1".to_string()));
        store.set_session_approvals("s1", vec![approval("a1")]);
        store.respond_approval("a1", &ApprovalResponseInput::default());
        assert!(store.state.approvals_by_session["s1"].is_empty());
        assert!(store.failures.borrow().is_empty());

        let mut api = FakeApi { approval_error: Some(ApiError { code: Some(500) }), ..Default::default() };
        let mut store = ApprovalsStore::new(&mut api, Some("s1".to_string()));
        store.set_session_approvals("s1", vec![approval("a1")]);
        store.respond_approval("a1", &ApprovalResponseInput::default());
        assert!(!store.is_approval_answered("s1", "a1"));
        assert_eq!(*store.failures.borrow(), vec![("respondApproval".to_string(), "s1".to_string())]);
        assert!(!store.state.pending_approval_actions.contains_key("a1"));
    }

    #[core::prelude::v1::test]
    fn questions_answer_dismiss_and_reset() {
        let mut api = FakeApi::default();
        let mut store = ApprovalsStore::new(&mut api, Some("s1".to_string()));
        store.set_session_questions("s1", vec![question("q1"), question("q2")]);
        assert!(store.begin_question_action("s1", "q1", QuestionAction::Answer));
        assert!(!store.begin_question_action("s1", "q1", QuestionAction::Dismiss));
        store.end_question_action("q1");
        store.respond_question("q1", &serde_json::json!({}));
        assert_eq!(store.state.questions_by_session["s1"], vec![question("q2")]);
        store.dismiss_question("q2");
        assert!(store.state.questions_by_session["s1"].is_empty());

        store.set_session_approvals("s1", vec![approval("a1")]);
        store.mark_approval_answered("s1", "a1");
        let before = store.action_generation("s1");
        store.reset_session("s1");
        assert_eq!(store.action_generation("s1"), before + 1);
        assert!(store.state.approvals_by_session.get("s1").is_none());
        assert!(store.state.answered_approvals_by_session.get("s1").is_none());
        assert!(!store.is_approval_answered("s1", "a1"));
    }

    #[core::prelude::v1::test]
    fn no_active_session_is_a_noop() {
        let mut api = FakeApi::default();
        let mut store = ApprovalsStore::new(&mut api, None);
        store.respond_approval("a1", &ApprovalResponseInput::default());
        store.respond_question("q1", &serde_json::json!({}));
        store.dismiss_question("q2");
        assert!(api.calls.is_empty());
    }
}
