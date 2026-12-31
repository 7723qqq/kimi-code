//! Mirror of `packages/app-i18n/src/locales/en/sideChat.ts` (locale data, 10 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/sideChat.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "Side Chat",
  "empty": "Read-only Q&A based on the current session context.\nThe conversation cannot be recovered after closing.",
  "placeholder": "Ask a question about the current session…",
  "send": "Send",
  "requiresSession": "Open a session to use side chat",
  "closeConfirmTitle": "Close side chat?",
  "closeConfirmMessage": "Closing will clear this side chat conversation and it cannot be recovered.",
  "closeConfirmMultipleMessage": "Closing {count} side chat tabs will clear their conversations and they cannot be recovered.",
  "closeConfirmAction": "Close side chat",
  "waitsForWorktree": "Side chat is available once the worktree is ready"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "Side Chat"),
        ("empty", "Read-only Q&A based on the current session context.\nThe conversation cannot be recovered after closing."),
        ("placeholder", "Ask a question about the current session…"),
        ("send", "Send"),
        ("requiresSession", "Open a session to use side chat"),
        ("closeConfirmTitle", "Close side chat?"),
        ("closeConfirmMessage", "Closing will clear this side chat conversation and it cannot be recovered."),
        ("closeConfirmMultipleMessage", "Closing {count} side chat tabs will clear their conversations and they cannot be recovered."),
        ("closeConfirmAction", "Close side chat"),
        ("waitsForWorktree", "Side chat is available once the worktree is ready"),
    ]
}
