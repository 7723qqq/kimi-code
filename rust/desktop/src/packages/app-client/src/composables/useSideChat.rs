//! Port of `packages/app-client/src/composables/useSideChat.ts` (72 lines).
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub use crate::packages::app_client::src::client::useSideChat::{
    load_persisted_pending_closes, persist_pending_close_delta, side_agent_key, PendingClose,
    SideChatTarget, SideChatTargets,
};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSideChat.ts";
pub const TS_LINES: usize = 72;

#[derive(Clone, Debug, Default)]
pub struct PendingInteraction {
    pub id: String,
    pub agent_id: String,
}

pub fn prune_closed_side_chat_interactions(
    approvals: &mut Vec<PendingInteraction>,
    questions: &mut Vec<PendingInteraction>,
    agent_id: &str,
) -> (usize, usize) {
    let a_before = approvals.len();
    approvals.retain(|a| a.agent_id != agent_id);
    let q_before = questions.len();
    questions.retain(|q| q.agent_id != agent_id);
    (a_before - approvals.len(), q_before - questions.len())
}

#[derive(Clone, Debug, Default)]
pub struct SharedSideChat {
    pub targets: SideChatTargets,
}

pub fn create_side_chat_state_adapter() -> SideChatTargets {
    SideChatTargets::new()
}

pub fn create_shared_side_chat() -> SharedSideChat {
    SharedSideChat::new()
}

pub fn use_side_chat() -> SharedSideChat {
    create_shared_side_chat()
}

impl SharedSideChat {
    pub fn new() -> Self {
        Self {
            targets: SideChatTargets::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn prunes_only_matching_agent_interactions() {
        let mut approvals = vec![
            PendingInteraction { id: "a1".into(), agent_id: "side-1".into() },
            PendingInteraction { id: "a2".into(), agent_id: "main".into() },
        ];
        let mut questions = vec![
            PendingInteraction { id: "q1".into(), agent_id: "side-1".into() },
        ];
        let removed = prune_closed_side_chat_interactions(&mut approvals, &mut questions, "side-1");
        assert_eq!(removed, (1, 1));
        assert_eq!(approvals.len(), 1);
        assert_eq!(approvals[0].id, "a2");
        assert!(questions.is_empty());
    }
}
