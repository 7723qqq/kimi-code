//! Port of packages/app-client/src/lib/sessionExecutionReadiness.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionExecutionStatus {
    Running,
    Paused,
    Unknown,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionExecutionState {
    pub turn_id: Option<String>,
    pub status: SessionExecutionStatus,
    pub resolving: bool,
}

pub fn is_session_execution_ready(state: &SessionExecutionState) -> bool {
    state.status == SessionExecutionStatus::Running && state.turn_id.is_some()
}

pub fn is_session_execution_settled(state: &SessionExecutionState, turn_active: bool) -> bool {
    if is_session_execution_ready(state) {
        return true;
    }
    if state.status == SessionExecutionStatus::Paused {
        return !state.resolving;
    }
    state.status != SessionExecutionStatus::Unknown && state.status != SessionExecutionStatus::Running && !turn_active
}

pub fn wait_for_session_execution(
    aborted: bool,
    initial: SessionExecutionState,
    turn_active: bool,
) -> Result<SessionExecutionState, &'static str> {
    if aborted {
        return Err("Session execution wait cancelled");
    }
    if is_session_execution_settled(&initial, turn_active) {
        return Ok(initial);
    }
    Err("Session execution wait cancelled")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_execution_readiness() {
        let running = SessionExecutionState {
            turn_id: Some("t1".into()),
            status: SessionExecutionStatus::Running,
            resolving: false,
        };
        assert!(is_session_execution_ready(&running));
        assert!(is_session_execution_settled(&running, true));
        let paused = SessionExecutionState { turn_id: None, status: SessionExecutionStatus::Paused, resolving: false };
        assert!(!is_session_execution_ready(&paused));
        assert!(is_session_execution_settled(&paused, true));
        let idle = SessionExecutionState { turn_id: None, status: SessionExecutionStatus::Idle, resolving: false };
        assert!(is_session_execution_settled(&idle, false));
        assert!(!is_session_execution_settled(&idle, true));
        let unknown = SessionExecutionState { turn_id: None, status: SessionExecutionStatus::Unknown, resolving: false };
        assert!(!is_session_execution_settled(&unknown, false));
    }
}