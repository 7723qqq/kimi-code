//! Port of `packages/app-client/src/stores/index.ts` (barrel re-exports).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables, ambiguous_glob_reexports)]

pub const TS_SOURCE: &str = "packages/app-client/src/stores/index.ts";

pub use super::approvals::ApprovalsHooks;
pub use super::auth::{AuthCheckResult, SwitchManagedWorkspaceOutcome};
pub use super::cliSessionImport::cli_session_import_store;
pub use super::config::ConfigHooks;
pub use super::connection::{get_event_conn, set_event_conn};
pub use super::files::files_store;
pub use super::hosts::{HostAccount, HostProviderCopy, HostSnapshotDiff, HostsHooks};
pub use super::mode::ModeHooks;
pub use super::model_switch_confirm::{ModelSwitchCompactionOutcome, ModelSwitchConfirmRequest};
pub use super::newSessionEnvironment::{NewSessionEnvironmentHost, NewSessionEnvironmentView, WorkspaceBranchesState};
pub use super::pinia::client_pinia;
pub use super::sessionInfo::{SessionContextInfoState, SessionFolderGitState, SessionFolderInfoRow};
pub use super::sessionList::SessionListHooks;
pub use super::sessionRating::{
    SESSION_RATING_EVALUATION_DELAY_MS, SESSION_RATING_THANKS_VISIBLE_MS, SESSION_RATING_UNDO_WINDOW_MS,
    SessionRatingOptions,
};
pub use super::session_runtime::SessionRuntime;
pub use super::tasks::{set_tasks_hooks, TasksHooks};
pub use super::worktrees::{
    WorktreeRemovalItem, WorktreeRemovalRequest, WorktreeRemovalState, WorktreeSessionRemovalFailure,
};
pub use super::workspaces::{
    WorkspaceLifecycleEvent, WorkspaceTrustError, WorkspaceTrustResult, WorkspacesHooks,
};
