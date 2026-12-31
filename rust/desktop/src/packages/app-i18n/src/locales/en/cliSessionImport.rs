//! Mirror of `packages/app-i18n/src/locales/en/cliSessionImport.ts` (locale data, 17 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/cliSessionImport.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "noticeTitle": "New Kimi Code CLI sessions are hidden from Desktop by default",
  "noticeMessage": "Sessions created in Kimi Code CLI (including VS Code / ACP) after this update no longer appear in Desktop automatically. Your existing sessions remain visible.\nTo use Kimi Code CLI sessions in Desktop, import them from the sidebar via \"Projects - List options - Import Sessions\".",
  "noticeConfirm": "Got it",
  "menuImport": "Import Sessions",
  "dialogTitle": "Import Kimi Code CLI sessions",
  "dialogSubtitle": "Select sessions to continue using in Desktop. Imported sessions are grouped by directory.",
  "searchPlaceholder": "Search title or directory, or paste a session ID / link",
  "emptyNothingToImport": "No Kimi Code CLI sessions to import",
  "emptyNoMatch": "No matching sessions",
  "untitled": "New Session",
  "selectedCount": "{n} selected",
  "noSelection": "No sessions selected",
  "importAction": "Import ({n})",
  "importedToast": "Imported {n} session(s)",
  "importPartialFailed": "Imported {succeeded} session(s); {failed} failed",
  "importFailedToast": "Import failed. Please try again later.",
  "loadFailed": "Failed to load sessions. Please try again later."
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("noticeTitle", "New Kimi Code CLI sessions are hidden from Desktop by default"),
        ("noticeMessage", "Sessions created in Kimi Code CLI (including VS Code / ACP) after this update no longer appear in Desktop automatically. Your existing sessions remain visible.\nTo use Kimi Code CLI sessions in Desktop, import them from the sidebar via \"Projects - List options - Import Sessions\"."),
        ("noticeConfirm", "Got it"),
        ("menuImport", "Import Sessions"),
        ("dialogTitle", "Import Kimi Code CLI sessions"),
        ("dialogSubtitle", "Select sessions to continue using in Desktop. Imported sessions are grouped by directory."),
        ("searchPlaceholder", "Search title or directory, or paste a session ID / link"),
        ("emptyNothingToImport", "No Kimi Code CLI sessions to import"),
        ("emptyNoMatch", "No matching sessions"),
        ("untitled", "New Session"),
        ("selectedCount", "{n} selected"),
        ("noSelection", "No sessions selected"),
        ("importAction", "Import ({n})"),
        ("importedToast", "Imported {n} session(s)"),
        ("importPartialFailed", "Imported {succeeded} session(s); {failed} failed"),
        ("importFailedToast", "Import failed. Please try again later."),
        ("loadFailed", "Failed to load sessions. Please try again later."),
    ]
}
