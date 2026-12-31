//! Mirror of `packages/app-i18n/src/locales/en/common.ts` (locale data, 13 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/common.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "confirm": "Confirm",
  "cancel": "Cancel",
  "close": "Close",
  "dismiss": "Dismiss",
  "loading": "Loading",
  "copy": "Copy",
  "decrease": "Decrease",
  "increase": "Increase",
  "errorBoundaryTitle": "Something went wrong",
  "errorBoundaryRetry": "Try again",
  "mascotLabel": "Kimi mascot",
  "browserControlTitle": "Kimi Browser Control",
  "browserOverlayTitle": "Kimi Browser Overlay"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("confirm", "Confirm"),
        ("cancel", "Cancel"),
        ("close", "Close"),
        ("dismiss", "Dismiss"),
        ("loading", "Loading"),
        ("copy", "Copy"),
        ("decrease", "Decrease"),
        ("increase", "Increase"),
        ("errorBoundaryTitle", "Something went wrong"),
        ("errorBoundaryRetry", "Try again"),
        ("mascotLabel", "Kimi mascot"),
        ("browserControlTitle", "Kimi Browser Control"),
        ("browserOverlayTitle", "Kimi Browser Overlay"),
    ]
}
