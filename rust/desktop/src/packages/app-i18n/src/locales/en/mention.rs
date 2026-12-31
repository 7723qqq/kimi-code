//! Mirror of `packages/app-i18n/src/locales/en/mention.ts` (locale data, 21 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/mention.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "searching": "Searching…",
  "searchingFor": "Searching for “{query}”…",
  "noMatch": "No matches",
  "skills": "Skills",
  "sessions": "Sessions",
  "backToMentions": "Back",
  "project": "Project",
  "global": "Global",
  "builtin": "Built-in",
  "plugin": "Plugin",
  "openSkill": "Open skill file",
  "copyPath": "Copy path",
  "attachmentUploadFailed": "Couldn’t add attachment. Remove it or drop the file in again to retry",
  "attachmentUploadInterrupted": "Adding attachment was interrupted. Remove it or drop the file in again to retry",
  "viewFullscreen": "View fullscreen",
  "mediaPreviewLoading": "Loading preview…",
  "mediaPreviewUploading": "Adding attachment — preview when ready",
  "mediaPreviewUnavailable": "Preview unavailable",
  "stateUploading": "Preparing",
  "stateUploaded": "Ready to send",
  "stateUploadFailed": "Failed"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("searching", "Searching…"),
        ("searchingFor", "Searching for “{query}”…"),
        ("noMatch", "No matches"),
        ("skills", "Skills"),
        ("sessions", "Sessions"),
        ("backToMentions", "Back"),
        ("project", "Project"),
        ("global", "Global"),
        ("builtin", "Built-in"),
        ("plugin", "Plugin"),
        ("openSkill", "Open skill file"),
        ("copyPath", "Copy path"),
        ("attachmentUploadFailed", "Couldn’t add attachment. Remove it or drop the file in again to retry"),
        ("attachmentUploadInterrupted", "Adding attachment was interrupted. Remove it or drop the file in again to retry"),
        ("viewFullscreen", "View fullscreen"),
        ("mediaPreviewLoading", "Loading preview…"),
        ("mediaPreviewUploading", "Adding attachment — preview when ready"),
        ("mediaPreviewUnavailable", "Preview unavailable"),
        ("stateUploading", "Preparing"),
        ("stateUploaded", "Ready to send"),
        ("stateUploadFailed", "Failed"),
    ]
}
