//! Mirror of `packages/app-i18n/src/locales/en/worktreeSession.ts` (locale data, 29 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/worktreeSession.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "mainDirectory": "Main Directory",
  "createdFrom": "Created from {ref}",
  "remoteBase": "Created from the latest remote code",
  "worktreeMissing": "Worktree directory does not exist",
  "directoryMissing": "Directory does not exist",
  "notPushed": "Not pushed",
  "detachedHead": "HEAD {'@'} {sha}",
  "detachedTooltip": "You are not on a branch. New commits may be lost.",
  "loadFailed": "Failed to load information.",
  "statsErrorTitle": "Unable to Count Changes",
  "statsErrorBody": "An error occurred while counting changes. Line counts are temporarily unavailable.",
  "prErrorTitle": "PR Status Not Updated",
  "prErrorBody": "Reading PR status timed out. The PR is temporarily unavailable.",
  "refreshErrorTitle": "Status Not Updated",
  "refreshErrorBody": "Refresh timed out. The data below is from the previous update.",
  "retry": "Retry",
  "copyOutput": "Copy Output",
  "outputCopied": "Copied",
  "copyFailed": "Copy failed",
  "refresh": "Refresh",
  "showError": "Show details",
  "rowWorktree": "Worktree",
  "rowSettingUp": "Creating Worktree",
  "rowInvalid": "Worktree directory does not exist",
  "prState": {
    "open": "Open",
    "closed": "Closed",
    "merged": "Merged",
    "draft": "Draft",
    "unknown": "Unknown"
  }
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("mainDirectory", "Main Directory"),
        ("createdFrom", "Created from {ref}"),
        ("remoteBase", "Created from the latest remote code"),
        ("worktreeMissing", "Worktree directory does not exist"),
        ("directoryMissing", "Directory does not exist"),
        ("notPushed", "Not pushed"),
        ("detachedHead", "HEAD {'@'} {sha}"),
        ("detachedTooltip", "You are not on a branch. New commits may be lost."),
        ("loadFailed", "Failed to load information."),
        ("statsErrorTitle", "Unable to Count Changes"),
        ("statsErrorBody", "An error occurred while counting changes. Line counts are temporarily unavailable."),
        ("prErrorTitle", "PR Status Not Updated"),
        ("prErrorBody", "Reading PR status timed out. The PR is temporarily unavailable."),
        ("refreshErrorTitle", "Status Not Updated"),
        ("refreshErrorBody", "Refresh timed out. The data below is from the previous update."),
        ("retry", "Retry"),
        ("copyOutput", "Copy Output"),
        ("outputCopied", "Copied"),
        ("copyFailed", "Copy failed"),
        ("refresh", "Refresh"),
        ("showError", "Show details"),
        ("rowWorktree", "Worktree"),
        ("rowSettingUp", "Creating Worktree"),
        ("rowInvalid", "Worktree directory does not exist"),
        ("prState.open", "Open"),
        ("prState.closed", "Closed"),
        ("prState.merged", "Merged"),
        ("prState.draft", "Draft"),
        ("prState.unknown", "Unknown"),
    ]
}
