//! Mirror of `packages/app-i18n/src/locales/en/worktree.ts` (locale data, 31 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/worktree.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "Git worktrees",
  "menu": "Worktrees…",
  "noWorkspace": "Select a workspace to manage its worktrees.",
  "remoteDisabled": "Worktrees are only available for local workspaces.",
  "repoRoot": "Repository",
  "currentCheckout": "Current checkout",
  "current": "current",
  "managed": "managed",
  "branch": "Branch",
  "refresh": "Refresh",
  "empty": "No worktrees yet.",
  "missing": "missing",
  "openSession": "Open session",
  "moveSession": "Move current session",
  "sessionBusy": "The current session is busy; wait for it to finish first.",
  "delete": "Delete",
  "createTitle": "Create a worktree",
  "namePlaceholder": "Name (optional)",
  "basePlaceholder": "Base branch or commit (optional)",
  "branchPlaceholder": "Branch (optional)",
  "create": "Create",
  "creating": "Creating…",
  "deleteTitle": "Remove {name}",
  "deleteSummary": "{uncommitted} uncommitted file(s), {commits} unique commit(s), {sessions} open session(s).",
  "hasSubmodules": "This worktree has submodules.",
  "locked": "This worktree is locked.",
  "discardAll": "Discard all local changes",
  "force": "Force removal",
  "confirmDelete": "Remove worktree",
  "cancel": "Cancel",
  "close": "Close"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Git worktrees"),
        ("menu", "Worktrees…"),
        ("noWorkspace", "Select a workspace to manage its worktrees."),
        ("remoteDisabled", "Worktrees are only available for local workspaces."),
        ("repoRoot", "Repository"),
        ("currentCheckout", "Current checkout"),
        ("current", "current"),
        ("managed", "managed"),
        ("branch", "Branch"),
        ("refresh", "Refresh"),
        ("empty", "No worktrees yet."),
        ("missing", "missing"),
        ("openSession", "Open session"),
        ("moveSession", "Move current session"),
        ("sessionBusy", "The current session is busy; wait for it to finish first."),
        ("delete", "Delete"),
        ("createTitle", "Create a worktree"),
        ("namePlaceholder", "Name (optional)"),
        ("basePlaceholder", "Base branch or commit (optional)"),
        ("branchPlaceholder", "Branch (optional)"),
        ("create", "Create"),
        ("creating", "Creating…"),
        ("deleteTitle", "Remove {name}"),
        ("deleteSummary", "{uncommitted} uncommitted file(s), {commits} unique commit(s), {sessions} open session(s)."),
        ("hasSubmodules", "This worktree has submodules."),
        ("locked", "This worktree is locked."),
        ("discardAll", "Discard all local changes"),
        ("force", "Force removal"),
        ("confirmDelete", "Remove worktree"),
        ("cancel", "Cancel"),
        ("close", "Close"),
    ]
}
