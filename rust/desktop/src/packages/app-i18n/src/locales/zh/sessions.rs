//! Mirror of `packages/app-i18n/src/locales/zh/sessions.ts` (locale data, 3 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/sessions.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "justNow": "刚刚",
  "notFound": "该会话已不存在",
  "openFailed": "无法打开该会话"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("justNow", "刚刚"),
        ("notFound", "该会话已不存在"),
        ("openFailed", "无法打开该会话"),
    ]
}
