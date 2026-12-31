//! Mirror of `packages/app-i18n/src/locales/en/layout.ts` (locale data, 3 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/layout.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "resizeHandleAria": "Resize sidebar width",
  "resizePreviewAria": "Resize preview panel width",
  "detailPanelAria": "Detail panel"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("resizeHandleAria", "Resize sidebar width"),
        ("resizePreviewAria", "Resize preview panel width"),
        ("detailPanelAria", "Detail panel"),
    ]
}
