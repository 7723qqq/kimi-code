use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub const TOWER_TEARDOWN_PROMPT: &str = "Tear down the tower: call tower.teardown() via TowerExec and report what it did. It refuses to destroy dirty worktrees unless forced.";

static TOWER_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default)]
pub struct TowerModeState {
    pub tower_mode_by_session: HashMap<String, bool>,
    pub pending_tower_by_session: HashMap<String, u64>,
}

pub fn mark_tower_pending(state: &mut TowerModeState, session_id: &str) -> u64 {
    let token = TOWER_WRITE_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    state.pending_tower_by_session.insert(session_id.to_string(), token);
    token
}

pub fn ack_tower_pending(state: &mut TowerModeState, session_id: &str, token: Option<u64>) -> bool {
    let Some(token) = token else { return false };
    if state.pending_tower_by_session.get(session_id) != Some(&token) {
        return false;
    }
    state.pending_tower_by_session.remove(session_id);
    true
}

pub fn fold_daemon_tower_mode(state: &mut TowerModeState, session_id: &str, daemon_mode: bool) {
    if state.pending_tower_by_session.contains_key(session_id) {
        return;
    }
    state.tower_mode_by_session.insert(session_id.to_string(), daemon_mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn guards_pending_tower_mode_writes() {
        assert!(TOWER_TEARDOWN_PROMPT.starts_with("Tear down the tower:"));
        let mut state = TowerModeState::default();
        let token = mark_tower_pending(&mut state, "s1");
        fold_daemon_tower_mode(&mut state, "s1", true);
        assert_eq!(state.tower_mode_by_session.get("s1"), None);
        assert!(ack_tower_pending(&mut state, "s1", Some(token)));
        fold_daemon_tower_mode(&mut state, "s1", true);
        assert_eq!(state.tower_mode_by_session.get("s1"), Some(&true));
    }
}