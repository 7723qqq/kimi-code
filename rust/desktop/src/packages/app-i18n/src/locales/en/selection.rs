//! Mirror of `packages/app-i18n/src/locales/en/selection.ts` (locale data, 6 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/selection.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "comment": "Comment",
  "addToChat": "Add to chat",
  "commentPlaceholder": "Write a comment…",
  "copyQuote": "Copy quote",
  "copyComment": "Copy comment",
  "quoteLabel": "Quote"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("comment", "Comment"),
        ("addToChat", "Add to chat"),
        ("commentPlaceholder", "Write a comment…"),
        ("copyQuote", "Copy quote"),
        ("copyComment", "Copy comment"),
        ("quoteLabel", "Quote"),
    ]
}
