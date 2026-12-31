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

type WorktreeSettingsOpener = Box<dyn Fn(&str)>;

thread_local! {
    static WORKTREE_SETTINGS_OPENER: std::cell::RefCell<Option<WorktreeSettingsOpener>> =
        const { std::cell::RefCell::new(None) };
}

/// `registerWorktreeSettingsOpener(opener)`: installs/clears the handler that
/// opens the worktree settings page from management toasts.
pub fn register_worktree_settings_opener(opener: Option<WorktreeSettingsOpener>) {
    WORKTREE_SETTINGS_OPENER.with(|slot| {
        *slot.borrow_mut() = opener;
    });
}

/// `openWorktreeSettings(workspaceId)`: invokes the registered opener, if any.
pub fn open_worktree_settings(workspace_id: &str) -> bool {
    WORKTREE_SETTINGS_OPENER.with(|slot| {
        if let Some(ref opener) = *slot.borrow() {
            opener(workspace_id);
            true
        } else {
            false
        }
    })
}

pub const WORKTREE_NOT_FOUND_CODE: i64 = 40428;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeInspectionItem {
    pub path: String,
    pub uncommitted_files: usize,
    pub unpushed_commits: usize,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeInspection {
    pub items: Vec<WorktreeInspectionItem>,
    pub errors: std::collections::BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeDeleteRisk {
    pub uncommitted_files: usize,
    pub unpushed_commits: usize,
    pub detached: bool,
}

pub fn risk_from(inspection: Option<&WorktreeInspection>, path: &str) -> Option<WorktreeDeleteRisk> {
    let item = inspection?.items.iter().find(|item| item.path == path)?;
    Some(WorktreeDeleteRisk {
        uncommitted_files: item.uncommitted_files,
        unpushed_commits: item.unpushed_commits,
        detached: item.branch.is_none(),
    })
}

pub fn is_gone(inspection: Option<&WorktreeInspection>, path: &str) -> bool {
    inspection.and_then(|insp| insp.errors.get(path).copied()) == Some(WORKTREE_NOT_FOUND_CODE)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeManageDialogsState {
    pub delete_dialog: Option<DeleteDialogState>,
    pub delete_request_pending: bool,
    pub batches: Vec<RemovalBatch>,
    pub batch_seq: u64,
    pub request_seq: u64,
    pub watching: bool,
    pub last_toast: Option<(String, bool)>,
}

impl WorktreeManageDialogsState {
    pub fn ensure_watching(&mut self) -> bool {
        if self.watching {
            return false;
        }
        self.watching = true;
        true
    }

    pub fn start_batch(&mut self, items: Vec<RemovalItem>) -> u64 {
        let _ = self.ensure_watching();
        self.batch_seq += 1;
        let id = self.batch_seq;
        self.batches.push(RemovalBatch { id, items, settled: false });
        self.delete_dialog = Some(DeleteDialogState::Progress { batchId: id });
        id
    }

    pub fn show_result_toast(&mut self, summary: String, failed: bool) {
        self.last_toast = Some((summary, failed));
    }

    pub fn mark_sessions_missing<S>(
        &self,
        sessions: &mut [S],
        path: &str,
        branch_deleted: bool,
        mut match_and_mark: impl FnMut(&mut S, &str, bool),
    ) {
        for session in sessions {
            match_and_mark(session, path, branch_deleted);
        }
    }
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeManageTarget {
    pub path: String,
    pub name: String,
    pub project_name: String,
    pub session_count: usize,
    pub branch: Option<String>,
    pub risk: Option<WorktreeDeleteRisk>,
}

pub trait WorktreeManageDialogsHost {
    fn inspect_worktrees(&mut self, paths: &[String]) -> Option<WorktreeInspection>;
    fn item_name(&self, path: &str) -> Option<String>;
    fn item_project_name(&self, path: &str) -> String;
    fn item_session_count(&self, path: &str) -> usize;
    fn item_branch(&self, path: &str) -> Option<String>;
    fn load_worktrees(&mut self);
    fn removal_for(&self, path: &str) -> Option<(RemovalItemState, Option<bool>)>;
    fn dismiss_removals(&mut self, paths: &[String]);
    fn enqueue_removals(&mut self, paths: &[(String, bool, usize)]);
    fn retry_failed_removals(&mut self, paths: &[String]);
    fn mark_sessions_missing(&mut self, path: &str, branch_deleted: bool);
    fn toast(&mut self, title: &str, manage: bool, replace: bool);
    fn track_remove_cancelled(&mut self, trigger: &str, batch_count: usize, delete_branch: bool);
    fn translate(&self, key: &str) -> String;
}

impl WorktreeManageDialogsState {
    pub fn toast_with_manage(
        &mut self,
        host: &mut dyn WorktreeManageDialogsHost,
        title: &str,
        manage: bool,
        replace: bool,
    ) {
        self.last_toast = Some((title.to_string(), manage));
        host.toast(title, manage, replace);
    }

    pub fn drop_batch(&mut self, id: u64) {
        self.batches.retain(|b| b.id != id);
    }

    pub fn sync_batches(&mut self, host: &mut dyn WorktreeManageDialogsHost) {
        let mut settled_indices = Vec::new();
        for (idx, batch) in self.batches.iter_mut().enumerate() {
            if batch.settled {
                continue;
            }
            for item in &mut batch.items {
                if let Some((next_state, branch_deleted)) = host.removal_for(&item.path) {
                    if let Some(sync) = sync_item(item.state, Some((next_state, branch_deleted))) {
                        if sync.mark_missing {
                            host.mark_sessions_missing(&item.path, sync.branchDeleted);
                        }
                        item.state = sync.next;
                    }
                }
            }
            if batch_can_settle(batch) {
                settled_indices.push(idx);
            }
        }
        let mut to_drop = Vec::new();
        for idx in settled_indices {
            let Some(batch) = self.batches.get_mut(idx) else {
                continue;
            };
            let batch_id = batch.id;
            let paths: Vec<String> = batch.items.iter().map(|i| i.path.clone()).collect();
            let (outcome, failed) = settle_batch(batch, self.delete_dialog.as_ref());
            host.dismiss_removals(&paths);
            match outcome {
                SettleOutcome::ShowResult => {
                    self.delete_dialog = Some(DeleteDialogState::Result { batchId: batch_id });
                }
                SettleOutcome::Close => {
                    self.delete_dialog = None;
                    let summary = host.translate("worktreeManage.removed");
                    self.toast_with_manage(host, &summary, failed, true);
                    to_drop.push(batch_id);
                }
                SettleOutcome::ToastOnly => {
                    let summary = host.translate("worktreeManage.removed");
                    self.toast_with_manage(host, &summary, failed, true);
                    to_drop.push(batch_id);
                }
            }
        }
        for id in to_drop {
            self.drop_batch(id);
        }
    }

    pub fn request_worktree_deletion(
        &mut self,
        host: &mut dyn WorktreeManageDialogsHost,
        paths: &[String],
    ) -> bool {
        if paths.is_empty() {
            return false;
        }
        self.request_seq += 1;
        let seq = self.request_seq;
        self.delete_request_pending = true;
        let inspection = host.inspect_worktrees(paths);
        if request_is_current(seq, self.request_seq) {
            self.delete_request_pending = false;
        } else {
            return false;
        }
        let mut targets = Vec::new();
        let mut gone = false;
        for path in paths {
            let Some(name) = host.item_name(path) else {
                continue;
            };
            if is_gone(inspection.as_ref(), path) {
                gone = true;
                continue;
            }
            targets.push(RemovalItem {
                path: path.clone(),
                name,
                state: RemovalItemState::Waiting,
            });
        }
        if gone {
            host.load_worktrees();
        }
        if targets.is_empty() {
            return false;
        }
        self.delete_dialog = Some(DeleteDialogState::Confirm {
            batch: targets.iter().map(|t| t.path.clone()).collect(),
            deleteBranch: false,
        });
        true
    }

    pub fn set_delete_branch(&mut self, value: bool) {
        if !can_set_delete_branch(self.delete_dialog.as_ref()) {
            return;
        }
        match &mut self.delete_dialog {
            Some(DeleteDialogState::Confirm { deleteBranch, .. }) => *deleteBranch = value,
            Some(DeleteDialogState::Session { deleteBranch, .. }) => *deleteBranch = value,
            _ => {}
        }
    }

    pub fn confirm_deletion(&mut self, host: &mut dyn WorktreeManageDialogsHost) -> Option<bool> {
        let state = self.delete_dialog.clone()?;
        match state {
            DeleteDialogState::Session {
                sessionId,
                busy,
                deleteBranch,
                hasBranch,
                otherSessions,
            } => {
                let with_branch =
                    confirm_session_decision(busy, true, deleteBranch, hasBranch, otherSessions)?;
                self.delete_dialog = Some(DeleteDialogState::Session {
                    sessionId,
                    busy: true,
                    deleteBranch,
                    hasBranch,
                    otherSessions,
                });
                Some(with_branch)
            }
            DeleteDialogState::Confirm { batch, deleteBranch } => {
                let count = batch.len();
                let queue_items: Vec<(String, bool, usize)> = batch
                    .iter()
                    .map(|path| (path.clone(), deleteBranch, count))
                    .collect();
                let items: Vec<RemovalItem> = batch
                    .iter()
                    .map(|path| RemovalItem {
                        path: path.clone(),
                        name: host.item_name(path).unwrap_or_else(|| path.clone()),
                        state: RemovalItemState::Waiting,
                    })
                    .collect();
                let _ = self.start_batch(items);
                host.enqueue_removals(&queue_items);
                Some(deleteBranch)
            }
            _ => None,
        }
    }

    pub fn retry_failed_deletion(&mut self, host: &mut dyn WorktreeManageDialogsHost) {
        let Some(failed_paths) = retry_failed_paths(&self.batches, self.delete_dialog.as_ref())
        else {
            if matches!(self.delete_dialog, Some(DeleteDialogState::Result { .. })) {
                self.delete_dialog = None;
            }
            return;
        };
        let batch_id = shown_batch_id(self.delete_dialog.as_ref());
        let retry_items: Vec<RemovalItem> = failed_paths
            .iter()
            .map(|p| RemovalItem {
                path: p.clone(),
                name: host.item_name(p).unwrap_or_else(|| p.clone()),
                state: RemovalItemState::Waiting,
            })
            .collect();
        if let Some(id) = batch_id {
            self.drop_batch(id);
        }
        if retry_items.is_empty() {
            self.delete_dialog = None;
            return;
        }
        let _ = self.start_batch(retry_items);
        host.retry_failed_removals(&failed_paths);
    }

    pub fn close_delete_dialog(&mut self, host: &mut dyn WorktreeManageDialogsHost) {
        let decision = close_decision(self.delete_dialog.as_ref());
        match decision {
            CloseOutcome::Blocked => {}
            CloseOutcome::Closed => {
                self.delete_dialog = None;
            }
            CloseOutcome::ClosedWithCancelTrack => {
                if let Some(DeleteDialogState::Confirm { batch, deleteBranch }) =
                    self.delete_dialog.take()
                {
                    host.track_remove_cancelled("manage_panel", batch.len(), deleteBranch);
                }
            }
            CloseOutcome::ClosedAndDropBatch => {
                if let Some(id) = shown_batch_id(self.delete_dialog.as_ref()) {
                    self.drop_batch(id);
                }
                self.delete_dialog = None;
            }
        }
    }

    pub fn request_session_deletion(
        &mut self,
        host: &mut dyn WorktreeManageDialogsHost,
        session_id: &str,
        path: &str,
        branch: Option<&str>,
        session_ids_on_path: &[String],
    ) -> Result<bool, &'static str> {
        self.request_seq += 1;
        let seq = self.request_seq;
        let inspection = host.inspect_worktrees(&[path.to_string()]);
        if !request_is_current(seq, self.request_seq) {
            return Ok(false);
        }
        if is_gone(inspection.as_ref(), path) {
            return Err("directoryMissing");
        }
        let other = other_session_count(session_ids_on_path, session_id);
        self.delete_dialog = Some(DeleteDialogState::Session {
            sessionId: session_id.to_string(),
            busy: false,
            deleteBranch: false,
            hasBranch: branch.is_some(),
            otherSessions: other,
        });
        Ok(true)
    }

    pub fn reset_worktree_manage_dialogs(&mut self) {
        self.request_seq += 1;
        self.delete_dialog = None;
        self.delete_request_pending = false;
        self.batches.clear();
    }
}

pub fn use_worktree_manage_dialogs() -> WorktreeManageDialogsState {
    WorktreeManageDialogsState::default()
}
