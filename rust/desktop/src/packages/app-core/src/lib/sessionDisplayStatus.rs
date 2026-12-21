//! Port of packages/app-core/src/lib/sessionDisplayStatus.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionDisplayStatus {
    AwaitingApproval,
    AwaitingQuestion,
    Running,
    Aborted,
    Unread,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingInteraction {
    None,
    Approval,
    Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastTurnReason {
    Completed,
    Cancelled,
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub struct SessionDisplayStatusInput {
    pub busy: bool,
    pub unread: bool,
    pub question_count: usize,
    pub approval_count: usize,
    pub pending_interaction: Option<PendingInteraction>,
    pub last_turn_reason: Option<LastTurnReason>,
}

impl Default for SessionDisplayStatusInput {
    fn default() -> Self {
        Self {
            busy: false,
            unread: false,
            question_count: 0,
            approval_count: 0,
            pending_interaction: None,
            last_turn_reason: None,
        }
    }
}

pub fn session_display_status(input: SessionDisplayStatusInput) -> SessionDisplayStatus {
    if input.approval_count > 0 {
        return SessionDisplayStatus::AwaitingApproval;
    }
    if input.question_count > 0 {
        return SessionDisplayStatus::AwaitingQuestion;
    }
    if input.pending_interaction == Some(PendingInteraction::Approval) {
        return SessionDisplayStatus::AwaitingApproval;
    }
    if input.pending_interaction == Some(PendingInteraction::Question) {
        return SessionDisplayStatus::AwaitingQuestion;
    }
    if input.busy {
        return SessionDisplayStatus::Running;
    }
    if input.last_turn_reason == Some(LastTurnReason::Failed) {
        return SessionDisplayStatus::Aborted;
    }
    if input.unread {
        return SessionDisplayStatus::Unread;
    }
    SessionDisplayStatus::Idle
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenTabAttention {
    Approval,
    Question,
    Aborted,
    Unread,
}

pub fn open_tab_attention(rows: &[SessionDisplayStatusInput]) -> Option<OpenTabAttention> {
    let mut best: Option<OpenTabAttention> = None;
    for row in rows {
        match session_display_status(*row) {
            SessionDisplayStatus::AwaitingApproval => return Some(OpenTabAttention::Approval),
            SessionDisplayStatus::AwaitingQuestion => best = Some(OpenTabAttention::Question),
            SessionDisplayStatus::Aborted => {
                if best != Some(OpenTabAttention::Question) {
                    best = Some(OpenTabAttention::Aborted);
                }
            }
            SessionDisplayStatus::Unread => {
                if best.is_none() {
                    best = Some(OpenTabAttention::Unread);
                }
            }
            _ => {}
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn prioritizes_interactions_over_busy_and_unread() {
        let approval = SessionDisplayStatusInput {
            approval_count: 1,
            busy: true,
            unread: true,
            ..Default::default()
        };
        assert_eq!(session_display_status(approval), SessionDisplayStatus::AwaitingApproval);
        let question = SessionDisplayStatusInput {
            pending_interaction: Some(PendingInteraction::Question),
            busy: true,
            ..Default::default()
        };
        assert_eq!(session_display_status(question), SessionDisplayStatus::AwaitingQuestion);
        let failed = SessionDisplayStatusInput {
            last_turn_reason: Some(LastTurnReason::Failed),
            unread: true,
            ..Default::default()
        };
        assert_eq!(session_display_status(failed), SessionDisplayStatus::Aborted);
        assert_eq!(
            session_display_status(SessionDisplayStatusInput { unread: true, ..Default::default() }),
            SessionDisplayStatus::Unread
        );
    }

    #[core::prelude::v1::test]
    fn open_tab_attention_promotes_highest_priority() {
        let unread = SessionDisplayStatusInput { unread: true, ..Default::default() };
        let failed = SessionDisplayStatusInput {
            last_turn_reason: Some(LastTurnReason::Failed),
            ..Default::default()
        };
        let question = SessionDisplayStatusInput { question_count: 1, ..Default::default() };
        assert_eq!(open_tab_attention(&[unread, failed]), Some(OpenTabAttention::Aborted));
        assert_eq!(open_tab_attention(&[unread, failed, question]), Some(OpenTabAttention::Question));
        assert_eq!(open_tab_attention(&[unread]), Some(OpenTabAttention::Unread));
        assert_eq!(open_tab_attention(&[]), None);
    }
}