//! Mirror of `packages/app-i18n/src/locales/en/question.ts` (locale data, 9 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/question.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "back": "Previous question",
  "nextQuestion": "Next question",
  "otherLabel": "Other",
  "otherPlaceholder": "Share your thoughts…",
  "submit": "Submit",
  "dismiss": "Dismiss",
  "minimize": "Minimize",
  "expand": "Expand",
  "hint": "↑↓ to choose · Enter to confirm"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("back", "Previous question"),
        ("nextQuestion", "Next question"),
        ("otherLabel", "Other"),
        ("otherPlaceholder", "Share your thoughts…"),
        ("submit", "Submit"),
        ("dismiss", "Dismiss"),
        ("minimize", "Minimize"),
        ("expand", "Expand"),
        ("hint", "↑↓ to choose · Enter to confirm"),
    ]
}
