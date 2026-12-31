//! Port of `packages/app-client/src/composables/useSessionActivity.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionActivity.ts";
pub const TS_LINES: usize = 113;

pub const TS_FUNCTIONS: &[&str] = &["useSessionActivity"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionActivityState {
    Idle,
    Running,
    AwaitingApproval,
    AwaitingQuestion,
}

impl SessionActivityState {
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionActivityState::Idle => "idle",
            SessionActivityState::Running => "running",
            SessionActivityState::AwaitingApproval => "awaiting-approval",
            SessionActivityState::AwaitingQuestion => "awaiting-question",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionActivityInput {
    pub active_session_id: Option<String>,
    pub in_flight: bool,
    pub is_starting_first_prompt: bool,
    pub turn_active: bool,
    pub prompt_pending: bool,
    pub continue_pending: bool,
    pub latest_main_agent_turn_running: bool,
    pub is_main_compacting_or_starting: bool,
    pub approvals: usize,
    pub questions: usize,
}

pub fn session_working(input: &SessionActivityInput) -> bool {
    if input.in_flight || input.turn_active || input.prompt_pending || input.continue_pending {
        return true;
    }
    if input.active_session_id.is_none() {
        return false;
    }
    input.latest_main_agent_turn_running || input.is_main_compacting_or_starting
}

pub fn session_activity_state(input: &SessionActivityInput) -> SessionActivityState {
    if input.active_session_id.is_none() {
        return SessionActivityState::Idle;
    }
    if input.approvals > 0 {
        return SessionActivityState::AwaitingApproval;
    }
    if input.questions > 0 {
        return SessionActivityState::AwaitingQuestion;
    }
    if session_working(input) {
        return SessionActivityState::Running;
    }
    SessionActivityState::Idle
}

pub fn busy_window_open_session(input: &SessionActivityInput) -> Option<&str> {
    match (input.active_session_id.as_deref(), session_working(input)) {
        (Some(sid), true) => Some(sid),
        _ => None,
    }
}

/// `observeSessionBusyWindow(input, onOpen, onClose)`.
pub fn observe_session_busy_window(
    input: &SessionActivityInput,
    on_open: &mut dyn FnMut(&str),
    on_close: &mut dyn FnMut(),
) {
    match busy_window_open_session(input) {
        Some(sid) => on_open(sid),
        None => on_close(),
    }
}

pub struct SessionActivityController;

pub fn create_session_activity() -> SessionActivityController {
    SessionActivityController
}

pub fn use_session_activity() -> SessionActivityController {
    create_session_activity()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> SessionActivityInput {
        SessionActivityInput { active_session_id: Some("s1".into()), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn computes_working_and_activity_precedence() {
        let base = input();
        assert!(!session_working(&base));
        assert_eq!(session_activity_state(&base), SessionActivityState::Idle);
        for flag in 0..6 {
            let mut next = base.clone();
            match flag {
                0 => next.in_flight = true,
                1 => next.turn_active = true,
                2 => next.prompt_pending = true,
                3 => next.continue_pending = true,
                4 => next.latest_main_agent_turn_running = true,
                _ => next.is_main_compacting_or_starting = true,
            }
            assert!(session_working(&next));
            assert_eq!(session_activity_state(&next), SessionActivityState::Running);
            assert_eq!(busy_window_open_session(&next), Some("s1"));
        }
        let no_session = SessionActivityInput { active_session_id: None, in_flight: true, ..Default::default() };
        assert_eq!(session_activity_state(&no_session), SessionActivityState::Idle);
        assert_eq!(busy_window_open_session(&no_session), None);
        let no_session_running = SessionActivityInput { active_session_id: None, is_main_compacting_or_starting: true, ..Default::default() };
        assert!(!session_working(&no_session_running));
        let approval = SessionActivityInput { approvals: 2, questions: 1, in_flight: true, ..base.clone() };
        assert_eq!(session_activity_state(&approval), SessionActivityState::AwaitingApproval);
        let question = SessionActivityInput { questions: 1, in_flight: true, ..base.clone() };
        assert_eq!(session_activity_state(&question), SessionActivityState::AwaitingQuestion);
        assert_eq!(busy_window_open_session(&base), None);
    }
}
