//! Mirror of `packages/app-i18n/src/locales/zh/selection.ts` (locale data, 6 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/selection.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "comment": "评论",
  "addToChat": "添加到对话",
  "commentPlaceholder": "写一句评论…",
  "copyQuote": "复制引用",
  "copyComment": "复制评论",
  "quoteLabel": "引用"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("comment", "评论"),
        ("addToChat", "添加到对话"),
        ("commentPlaceholder", "写一句评论…"),
        ("copyQuote", "复制引用"),
        ("copyComment", "复制评论"),
        ("quoteLabel", "引用"),
    ]
}
