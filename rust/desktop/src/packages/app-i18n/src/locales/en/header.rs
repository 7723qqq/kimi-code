//! Mirror of `packages/app-i18n/src/locales/en/header.ts` (locale data, 40 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/header.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "openInEditor": "Open in editor",
  "openInEditorShort": "Open",
  "openInApp": "Open in {app}",
  "chooseOpenApp": "Choose application",
  "copyAll": "Copy all as Markdown",
  "copyFinalSummary": "Copy final summary",
  "copied": "Copied",
  "lastUsed": "Last used",
  "copyPath": "Copy path",
  "changed": "{n} changed",
  "gitTooltip": "Open Files > Changed",
  "detached": "detached",
  "openPr": "Open pull request",
  "options": "Options",
  "copySessionId": "Copy session ID",
  "copySessionLink": "Copy session link",
  "pinSession": "Pin",
  "unpinSession": "Unpin",
  "renameSession": "Rename",
  "forkSession": "Fork session",
  "archiveSession": "Archive",
  "markSessionDone": "Mark as done",
  "reopenSession": "Mark as open",
  "exportSession": "Export session",
  "reloadSession": "Reload session",
  "sessionReloaded": "Session reloaded.",
  "devBadge": "Running in development mode",
  "sessionInfo": "Session info",
  "showSessionInfo": "Show session info",
  "hideSessionInfo": "Hide session info",
  "sessionInfoLoadFailed": "Couldn’t load folder info",
  "sessionInfoNonGit": "Not a Git repository",
  "sessionInfoPrimary": "Primary",
  "sessionInfoChanges": "Changes",
  "sessionInfoNoChanges": "No changes",
  "sessionInfoLoading": "Loading",
  "sessionInfoOpenedTabs": "Open tabs",
  "sessionInfoAvailableTabs": "Available to open",
  "sessionInfoMore": "View more ({count})",
  "debugContextMenu": "Show hidden context"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("openInEditor", "Open in editor"),
        ("openInEditorShort", "Open"),
        ("openInApp", "Open in {app}"),
        ("chooseOpenApp", "Choose application"),
        ("copyAll", "Copy all as Markdown"),
        ("copyFinalSummary", "Copy final summary"),
        ("copied", "Copied"),
        ("lastUsed", "Last used"),
        ("copyPath", "Copy path"),
        ("changed", "{n} changed"),
        ("gitTooltip", "Open Files > Changed"),
        ("detached", "detached"),
        ("openPr", "Open pull request"),
        ("options", "Options"),
        ("copySessionId", "Copy session ID"),
        ("copySessionLink", "Copy session link"),
        ("pinSession", "Pin"),
        ("unpinSession", "Unpin"),
        ("renameSession", "Rename"),
        ("forkSession", "Fork session"),
        ("archiveSession", "Archive"),
        ("markSessionDone", "Mark as done"),
        ("reopenSession", "Mark as open"),
        ("exportSession", "Export session"),
        ("reloadSession", "Reload session"),
        ("sessionReloaded", "Session reloaded."),
        ("devBadge", "Running in development mode"),
        ("sessionInfo", "Session info"),
        ("showSessionInfo", "Show session info"),
        ("hideSessionInfo", "Hide session info"),
        ("sessionInfoLoadFailed", "Couldn’t load folder info"),
        ("sessionInfoNonGit", "Not a Git repository"),
        ("sessionInfoPrimary", "Primary"),
        ("sessionInfoChanges", "Changes"),
        ("sessionInfoNoChanges", "No changes"),
        ("sessionInfoLoading", "Loading"),
        ("sessionInfoOpenedTabs", "Open tabs"),
        ("sessionInfoAvailableTabs", "Available to open"),
        ("sessionInfoMore", "View more ({count})"),
        ("debugContextMenu", "Show hidden context"),
    ]
}
