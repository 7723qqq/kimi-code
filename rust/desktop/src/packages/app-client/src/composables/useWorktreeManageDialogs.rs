//! Port of `packages/app-client/src/composables/useWorktreeManageDialogs.ts`.
//!
//! The TS module owns module-level Vue refs for the worktree delete dialogs.
//! Rust keeps the pure batch bookkeeping: which batch is shown, settling,
//! retrying failed items and the close/confirm guards.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorktreeManageDialogs.ts";
pub const TS_LINES: usize = 410;

pub const TS_FUNCTIONS: &[&str] = &[
    "registerWorktreeSettingsOpener",
    "openWorktreeSettings",
    "toastWithManage",
    "useWorktreeManageDialogs",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("WorktreeDeleteConfirmState", "interface"),
    ("WorktreeDeleteProgressState", "interface"),
    ("WorktreeSessionDeleteState", "interface"),
    ("WorktreeDeleteDialogState", "type"),
    ("WorktreeSessionDeleteRequest", "interface"),
    ("WorktreeSessionDeleteResult", "type"),
    ("toastWithManage", "function"),
    ("resetWorktreeManageDialogs", "function"),
    ("useWorktreeManageDialogs", "function"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalItemState {
    Waiting,
    Deleted,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemovalItem {
    pub path: String,
    pub name: String,
    pub state: RemovalItemState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemovalBatch {
    pub id: u64,
    pub items: Vec<RemovalItem>,
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeleteDialogState {
    Confirm { batch: Vec<String>, deleteBranch: bool },
    Progress { batchId: u64 },
    Result { batchId: u64 },
    Session { sessionId: String, busy: bool, deleteBranch: bool, hasBranch: bool, otherSessions: usize },
}

/// `shownBatchId`: the batch id while a progress/result dialog is open.
pub fn shown_batch_id(state: Option<&DeleteDialogState>) -> Option<u64> {
    match state {
        Some(DeleteDialogState::Progress { batchId }) | Some(DeleteDialogState::Result { batchId }) => Some(*batchId),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettleOutcome {
    /// A failed batch stays in a result dialog.
    ShowResult,
    /// Otherwise the dialog closes.
    Close,
    /// The batch is not the one shown: only the toast is emitted.
    ToastOnly,
}

/// `settleBatch`: mark settled, then decide whether to keep the result dialog.
pub fn settle_batch(batch: &mut RemovalBatch, dialog_state: Option<&DeleteDialogState>) -> (SettleOutcome, bool) {
    batch.settled = true;
    let failed = batch.items.iter().any(|item| item.state == RemovalItemState::Failed);
    let shown = shown_batch_id(dialog_state) == Some(batch.id);
    if failed && shown {
        (SettleOutcome::ShowResult, failed)
    } else if shown {
        (SettleOutcome::Close, failed)
    } else {
        (SettleOutcome::ToastOnly, failed)
    }
}

/// A batch settles once every item is deleted or failed.
pub fn batch_can_settle(batch: &RemovalBatch) -> bool {
    !batch.settled
        && batch
            .items
            .iter()
            .all(|item| matches!(item.state, RemovalItemState::Deleted | RemovalItemState::Failed))
}

/// `syncBatches`: merge store removal states into a batch item; a newly
/// deleted item marks its sessions missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemovalSync {
    pub next: RemovalItemState,
    pub branchDeleted: bool,
    pub mark_missing: bool,
}

pub fn sync_item(item_state: RemovalItemState, removal: Option<(RemovalItemState, Option<bool>)>) -> Option<RemovalSync> {
    let (state, branch_deleted) = removal?;
    let mark_missing = item_state != RemovalItemState::Deleted && state == RemovalItemState::Deleted;
    Some(RemovalSync { next: state, branchDeleted: branch_deleted == Some(true), mark_missing })
}

/// `retryFailedDeletion`: failed paths in the shown batch, or none.
pub fn retry_failed_paths(batches: &[RemovalBatch], state: Option<&DeleteDialogState>) -> Option<Vec<String>> {
    let Some(DeleteDialogState::Result { batchId }) = state else {
        return None;
    };
    let batch = batches.iter().find(|batch| batch.id == *batchId)?;
    Some(
        batch
            .items
            .iter()
            .filter(|item| item.state == RemovalItemState::Failed)
            .map(|item| item.path.clone())
            .collect(),
    )
}

/// `closeDeleteDialog` guard: a busy session dialog cannot close; the rest
/// close and, for the confirm phase, emit a cancelled telemetry event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseOutcome {
    Blocked,
    Closed,
    /// Confirm-phase close also tracks a cancellation.
    ClosedWithCancelTrack,
    /// Result-phase close drops the batch.
    ClosedAndDropBatch,
}

pub fn close_decision(state: Option<&DeleteDialogState>) -> CloseOutcome {
    match state {
        None => CloseOutcome::Closed,
        Some(DeleteDialogState::Session { busy: true, .. }) => CloseOutcome::Blocked,
        Some(DeleteDialogState::Session { .. }) => CloseOutcome::Closed,
        Some(DeleteDialogState::Confirm { .. }) => CloseOutcome::ClosedWithCancelTrack,
        Some(DeleteDialogState::Result { .. }) => CloseOutcome::ClosedAndDropBatch,
        Some(DeleteDialogState::Progress { .. }) => CloseOutcome::Closed,
    }
}

/// `confirmDeletion`: a busy session or missing runner is ignored; otherwise
/// the session runner gets the effective delete-branch flag.
pub fn confirm_session_decision(busy: bool, has_runner: bool, delete_branch: bool, has_branch: bool, other_sessions: usize) -> Option<bool> {
    if busy || !has_runner {
        return None;
    }
    Some(delete_branch && has_branch && other_sessions == 0)
}

/// `setDeleteBranch` guard: only confirm states (or a non-busy session) accept it.
pub fn can_set_delete_branch(state: Option<&DeleteDialogState>) -> bool {
    match state {
        Some(DeleteDialogState::Confirm { .. }) => true,
        Some(DeleteDialogState::Session { busy, .. }) => !busy,
        _ => false,
    }
}

/// `requestWorktreeDeletion` target-building result for one path.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetOutcome {
    Gone,
    Target { path: String, sessions: usize },
    Skip,
}

pub fn target_for_path(
    worktree_sessions: Option<usize>,
    inspection_sessions: Option<usize>,
    gone: bool,
) -> TargetOutcome {
    if gone {
        return TargetOutcome::Gone;
    }
    let Some(worktree_sessions) = worktree_sessions else {
        return TargetOutcome::Skip;
    };
    TargetOutcome::Target {
        path: String::new(),
        sessions: inspection_sessions.unwrap_or(worktree_sessions),
    }
}

/// `requestSessionDeletion`: other sessions in the same worktree.
pub fn other_session_count(session_ids: &[String], request_session_id: &str) -> usize {
    session_ids.iter().filter(|id| id.as_str() != request_session_id).count()
}

/// A stale request (a newer one started) returns `{ confirmed: false }`.
pub fn request_is_current(seq: u64, current_seq: u64) -> bool {
    seq == current_seq
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, state: RemovalItemState) -> RemovalItem {
        RemovalItem { path: path.to_string(), name: path.to_string(), state }
    }

    fn batch(id: u64, states: &[RemovalItemState]) -> RemovalBatch {
        RemovalBatch {
            id,
            items: states.iter().enumerate().map(|(index, state)| item(&format!("p{index}"), *state)).collect(),
            settled: false,
        }
    }

    #[core::prelude::v1::test]
    fn finds_the_shown_batch() {
        assert_eq!(shown_batch_id(None), None);
        assert_eq!(shown_batch_id(Some(&DeleteDialogState::Progress { batchId: 3 })), Some(3));
        assert_eq!(shown_batch_id(Some(&DeleteDialogState::Result { batchId: 4 })), Some(4));
        assert_eq!(shown_batch_id(Some(&DeleteDialogState::Confirm { batch: vec![], deleteBranch: false })), None);
    }

    #[core::prelude::v1::test]
    fn settles_batches_by_outcome() {
        let mut failed = batch(1, &[RemovalItemState::Deleted, RemovalItemState::Failed]);
        let state = DeleteDialogState::Progress { batchId: 1 };
        assert_eq!(settle_batch(&mut failed, Some(&state)), (SettleOutcome::ShowResult, true));
        assert!(failed.settled);

        let mut ok = batch(2, &[RemovalItemState::Deleted]);
        let state = DeleteDialogState::Progress { batchId: 2 };
        assert_eq!(settle_batch(&mut ok, Some(&state)), (SettleOutcome::Close, false));

        let mut other = batch(3, &[RemovalItemState::Deleted]);
        assert_eq!(settle_batch(&mut other, Some(&state)), (SettleOutcome::ToastOnly, false));

        assert!(batch_can_settle(&batch(4, &[RemovalItemState::Deleted, RemovalItemState::Failed])));
        assert!(!batch_can_settle(&batch(5, &[RemovalItemState::Waiting])));
        let settled = RemovalBatch { settled: true, ..batch(6, &[RemovalItemState::Deleted]) };
        assert!(!batch_can_settle(&settled));
    }

    #[core::prelude::v1::test]
    fn syncs_removal_states() {
        assert_eq!(sync_item(RemovalItemState::Waiting, None), None);
        assert_eq!(
            sync_item(RemovalItemState::Waiting, Some((RemovalItemState::Deleted, Some(true)))),
            Some(RemovalSync { next: RemovalItemState::Deleted, branchDeleted: true, mark_missing: true })
        );
        assert_eq!(
            sync_item(RemovalItemState::Deleted, Some((RemovalItemState::Deleted, None))),
            Some(RemovalSync { next: RemovalItemState::Deleted, branchDeleted: false, mark_missing: false })
        );
        assert_eq!(
            sync_item(RemovalItemState::Waiting, Some((RemovalItemState::Failed, None))),
            Some(RemovalSync { next: RemovalItemState::Failed, branchDeleted: false, mark_missing: false })
        );
    }

    #[core::prelude::v1::test]
    fn collects_retry_paths_from_the_result_batch() {
        let batches = vec![batch(1, &[RemovalItemState::Failed, RemovalItemState::Deleted, RemovalItemState::Failed])];
        let result = DeleteDialogState::Result { batchId: 1 };
        assert_eq!(
            retry_failed_paths(&batches, Some(&result)),
            Some(vec!["p0".to_string(), "p2".to_string()])
        );
        assert_eq!(retry_failed_paths(&batches, Some(&DeleteDialogState::Progress { batchId: 1 })), None);
        assert_eq!(retry_failed_paths(&batches, Some(&DeleteDialogState::Result { batchId: 9 })), None);
    }

    #[core::prelude::v1::test]
    fn decides_close_confirm_and_branch_flags() {
        assert_eq!(close_decision(None), CloseOutcome::Closed);
        let busy = DeleteDialogState::Session { sessionId: "s".into(), busy: true, deleteBranch: false, hasBranch: true, otherSessions: 0 };
        assert_eq!(close_decision(Some(&busy)), CloseOutcome::Blocked);
        let idle = DeleteDialogState::Session { sessionId: "s".into(), busy: false, deleteBranch: false, hasBranch: true, otherSessions: 0 };
        assert_eq!(close_decision(Some(&idle)), CloseOutcome::Closed);
        assert_eq!(close_decision(Some(&DeleteDialogState::Confirm { batch: vec![], deleteBranch: false })), CloseOutcome::ClosedWithCancelTrack);
        assert_eq!(close_decision(Some(&DeleteDialogState::Result { batchId: 1 })), CloseOutcome::ClosedAndDropBatch);

        assert_eq!(confirm_session_decision(false, true, true, true, 0), Some(true));
        assert_eq!(confirm_session_decision(false, true, true, true, 1), Some(false));
        assert_eq!(confirm_session_decision(false, true, true, false, 0), Some(false));
        assert_eq!(confirm_session_decision(true, true, true, true, 0), None);
        assert_eq!(confirm_session_decision(false, false, true, true, 0), None);

        assert!(can_set_delete_branch(Some(&DeleteDialogState::Confirm { batch: vec![], deleteBranch: false })));
        assert!(!can_set_delete_branch(Some(&busy)));
        assert!(can_set_delete_branch(Some(&idle)));
        assert!(!can_set_delete_branch(Some(&DeleteDialogState::Progress { batchId: 1 })));
        assert!(!can_set_delete_branch(None));
    }

    #[core::prelude::v1::test]
    fn builds_targets_and_counts_sessions() {
        assert_eq!(target_for_path(Some(2), Some(3), true), TargetOutcome::Gone);
        assert_eq!(target_for_path(None, None, false), TargetOutcome::Skip);
        assert_eq!(
            target_for_path(Some(2), Some(3), false),
            TargetOutcome::Target { path: String::new(), sessions: 3 }
        );
        assert_eq!(
            target_for_path(Some(2), None, false),
            TargetOutcome::Target { path: String::new(), sessions: 2 }
        );
        assert_eq!(other_session_count(&["a".to_string(), "b".to_string(), "c".to_string()], "b"), 2);
        assert!(request_is_current(5, 5));
        assert!(!request_is_current(4, 5));
    }
}
