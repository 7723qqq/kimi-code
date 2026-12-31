//! Mirror of `packages/app-i18n/src/locales/zh/question.ts` (locale data, 9 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/question.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "back": "上一题",
  "nextQuestion": "下一题",
  "otherLabel": "其他",
  "otherPlaceholder": "说说你的想法…",
  "submit": "提交",
  "dismiss": "放弃",
  "minimize": "最小化",
  "expand": "展开",
  "hint": "↑↓ 选择 · Enter 确认"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("back", "上一题"),
        ("nextQuestion", "下一题"),
        ("otherLabel", "其他"),
        ("otherPlaceholder", "说说你的想法…"),
        ("submit", "提交"),
        ("dismiss", "放弃"),
        ("minimize", "最小化"),
        ("expand", "展开"),
        ("hint", "↑↓ 选择 · Enter 确认"),
    ]
}
