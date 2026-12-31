//! Mirror of `packages/app-i18n/src/locales/zh/sideChat.ts` (locale data, 10 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/sideChat.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "title": "侧边聊天",
  "empty": "基于当前会话上下文的只读问答，关闭后对话无法恢复",
  "placeholder": "询问当前会话相关的问题…",
  "send": "发送",
  "requiresSession": "请先打开一个会话，再使用侧边聊天",
  "closeConfirmTitle": "关闭侧边聊天？",
  "closeConfirmMessage": "关闭后当前侧边聊天记录将被清除且无法恢复。",
  "closeConfirmMultipleMessage": "将关闭 {count} 个侧边聊天标签页，其中的聊天记录将被清除且无法恢复。",
  "closeConfirmAction": "关闭侧边聊天",
  "waitsForWorktree": "工作树就绪后才能使用侧边聊天"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("title", "侧边聊天"),
        ("empty", "基于当前会话上下文的只读问答，关闭后对话无法恢复"),
        ("placeholder", "询问当前会话相关的问题…"),
        ("send", "发送"),
        ("requiresSession", "请先打开一个会话，再使用侧边聊天"),
        ("closeConfirmTitle", "关闭侧边聊天？"),
        ("closeConfirmMessage", "关闭后当前侧边聊天记录将被清除且无法恢复。"),
        ("closeConfirmMultipleMessage", "将关闭 {count} 个侧边聊天标签页，其中的聊天记录将被清除且无法恢复。"),
        ("closeConfirmAction", "关闭侧边聊天"),
        ("waitsForWorktree", "工作树就绪后才能使用侧边聊天"),
    ]
}
