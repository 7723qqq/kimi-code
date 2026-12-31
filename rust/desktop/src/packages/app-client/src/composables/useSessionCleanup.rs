//! Port of `packages/app-client/src/composables/useSessionCleanup.ts`.
//!
//! `forgetSession` fans out over every store; Rust models the fan-out as an
//! ordered action stream consumed by the host so the cleanup sequence stays
//! verifiable without global reactive stores.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useSessionCleanup.ts";
pub const TS_LINES: usize = 76;

pub const TS_FUNCTIONS: &[&str] = &["useSessionCleanup"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupAction {
    SessionReadScopeForget,
    ComposerAttachmentClear,
    ConnectionForgetSession,
    AuxiliaryConversationsForget,
    MainConversationsForget,
    MainConversationProjectorForget,
    ClearSideChatForSession,
    SessionsRemoveSession,
    SessionRuntimeDispose,
    ApprovalsResetSession,
    TasksResetSession,
    AgentStatesForgetSession,
    GoalResetSession,
    FilesClearGitStatus,
    FilesClearFileTree,
    SessionInfoDiscard,
    PromptClearOptimisticMessages,
    InteractionNotificationsForget,
    MainTurnLifecycleForget,
    PromptForgetLocalTurnState,
    WarningsForgetSessionWarnings,
    PromptClearQueued,
    PromptClearQueue,
    PromptSetPendingCompactionNone,
    PromptClearInFlight,
    ModeDeleteSessionFlags,
    PermissionsClearSession,
    ModeSavePlanModeToStorage,
    ModeSaveSwarmModeToStorage,
    ModeSaveTowerModeToStorage,
    ModeSaveGoalModeToStorage,
    PinnedOrderingUnpinSession,
    SessionViewsClearUnread,
}

pub const CLEANUP_ACTIONS: &[CleanupAction] = &[
    CleanupAction::SessionReadScopeForget,
    CleanupAction::ComposerAttachmentClear,
    CleanupAction::ConnectionForgetSession,
    CleanupAction::AuxiliaryConversationsForget,
    CleanupAction::MainConversationsForget,
    CleanupAction::MainConversationProjectorForget,
    CleanupAction::ClearSideChatForSession,
    CleanupAction::SessionsRemoveSession,
    CleanupAction::SessionRuntimeDispose,
    CleanupAction::ApprovalsResetSession,
    CleanupAction::TasksResetSession,
    CleanupAction::AgentStatesForgetSession,
    CleanupAction::GoalResetSession,
    CleanupAction::FilesClearGitStatus,
    CleanupAction::FilesClearFileTree,
    CleanupAction::SessionInfoDiscard,
    CleanupAction::PromptClearOptimisticMessages,
    CleanupAction::InteractionNotificationsForget,
    CleanupAction::MainTurnLifecycleForget,
    CleanupAction::PromptForgetLocalTurnState,
    CleanupAction::WarningsForgetSessionWarnings,
    CleanupAction::PromptClearQueued,
    CleanupAction::PromptClearQueue,
    CleanupAction::PromptSetPendingCompactionNone,
    CleanupAction::PromptClearInFlight,
    CleanupAction::ModeDeleteSessionFlags,
    CleanupAction::PermissionsClearSession,
    CleanupAction::ModeSavePlanModeToStorage,
    CleanupAction::ModeSaveSwarmModeToStorage,
    CleanupAction::ModeSaveTowerModeToStorage,
    CleanupAction::ModeSaveGoalModeToStorage,
    CleanupAction::PinnedOrderingUnpinSession,
    CleanupAction::SessionViewsClearUnread,
];

pub fn forget_session(session_id: &str, mut sink: impl FnMut(CleanupAction, &str)) {
    for action in CLEANUP_ACTIONS {
        sink(*action, session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn emits_every_cleanup_step_in_ts_order() {
        let mut seen = Vec::new();
        forget_session("s1", |action, session_id| seen.push((action, session_id.to_string())));
        assert_eq!(seen.len(), CLEANUP_ACTIONS.len());
        assert_eq!(seen[0], (CleanupAction::SessionReadScopeForget, "s1".to_string()));
        assert_eq!(seen[7].0, CleanupAction::SessionsRemoveSession);
        assert_eq!(seen[25].0, CleanupAction::ModeDeleteSessionFlags);
        assert_eq!(seen[31].0, CleanupAction::PinnedOrderingUnpinSession);
        assert_eq!(seen.last().unwrap().0, CleanupAction::SessionViewsClearUnread);
        assert!(seen.iter().all(|(_, id)| id == "s1"));
        assert_eq!(CLEANUP_ACTIONS.len(), 33);
    }
}
