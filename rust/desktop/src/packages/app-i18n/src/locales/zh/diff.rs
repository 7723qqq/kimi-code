//! Mirror of `packages/app-i18n/src/locales/zh/diff.ts` (locale data, 12 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/diff.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "aheadTitle": "领先远程",
  "behindTitle": "落后远程",
  "fileCountOne": "{number} 个文件",
  "fileCountOther": "{number} 个文件",
  "empty": "无 git 改动",
  "clean": "工作区干净，无改动",
  "back": "返回",
  "loading": "正在加载 diff…",
  "noDiff": "该文件没有行级改动",
  "emptyFile": "空文件",
  "list": "列表",
  "tree": "树形"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("aheadTitle", "领先远程"),
        ("behindTitle", "落后远程"),
        ("fileCountOne", "{number} 个文件"),
        ("fileCountOther", "{number} 个文件"),
        ("empty", "无 git 改动"),
        ("clean", "工作区干净，无改动"),
        ("back", "返回"),
        ("loading", "正在加载 diff…"),
        ("noDiff", "该文件没有行级改动"),
        ("emptyFile", "空文件"),
        ("list", "列表"),
        ("tree", "树形"),
    ]
}
