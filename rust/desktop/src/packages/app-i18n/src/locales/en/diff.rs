//! Mirror of `packages/app-i18n/src/locales/en/diff.ts` (locale data, 12 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/diff.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "aheadTitle": "ahead of remote",
  "behindTitle": "behind remote",
  "fileCountOne": "{number} file",
  "fileCountOther": "{number} files",
  "empty": "No git changes",
  "clean": "Working tree clean, no changes",
  "back": "Back",
  "loading": "Loading diff…",
  "noDiff": "No line changes for this file",
  "emptyFile": "Empty file",
  "list": "List",
  "tree": "Tree"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("aheadTitle", "ahead of remote"),
        ("behindTitle", "behind remote"),
        ("fileCountOne", "{number} file"),
        ("fileCountOther", "{number} files"),
        ("empty", "No git changes"),
        ("clean", "Working tree clean, no changes"),
        ("back", "Back"),
        ("loading", "Loading diff…"),
        ("noDiff", "No line changes for this file"),
        ("emptyFile", "Empty file"),
        ("list", "List"),
        ("tree", "Tree"),
    ]
}
