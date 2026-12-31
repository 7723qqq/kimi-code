//! Mirror of `packages/app-i18n/src/locales/zh/layout.ts` (locale data, 3 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/layout.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "resizeHandleAria": "调整侧栏宽度",
  "resizePreviewAria": "调整预览面板宽度",
  "detailPanelAria": "详情面板"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("resizeHandleAria", "调整侧栏宽度"),
        ("resizePreviewAria", "调整预览面板宽度"),
        ("detailPanelAria", "详情面板"),
    ]
}
