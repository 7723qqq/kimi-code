//! Mirror of `packages/app-i18n/src/locales/en/mediaPreview.ts` (locale data, 13 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/mediaPreview.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "copyImage": "Copy image",
  "copyPath": "Copy path",
  "saveAs": "Save as…",
  "reveal": "Reveal in folder",
  "openDefault": "Open with default app",
  "prevImage": "Previous image",
  "nextImage": "Next image",
  "copyFailed": "Failed to copy",
  "saveFailed": "Failed to save",
  "revealFailed": "Could not open the containing folder",
  "openFailed": "Could not open the file",
  "mute": "Mute",
  "unmute": "Unmute"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("copyImage", "Copy image"),
        ("copyPath", "Copy path"),
        ("saveAs", "Save as…"),
        ("reveal", "Reveal in folder"),
        ("openDefault", "Open with default app"),
        ("prevImage", "Previous image"),
        ("nextImage", "Next image"),
        ("copyFailed", "Failed to copy"),
        ("saveFailed", "Failed to save"),
        ("revealFailed", "Could not open the containing folder"),
        ("openFailed", "Could not open the file"),
        ("mute", "Mute"),
        ("unmute", "Unmute"),
    ]
}
