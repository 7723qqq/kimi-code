//! Mirror of `packages/app-i18n/src/locales/zh/terminal.ts` (locale data, 20 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/terminal.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "closeRunningTitle": "关闭正在运行的终端？",
  "closeRunningMessage": "以下标签页中仍有程序运行，关闭会终止这些程序：",
  "closeRunningConfirm": "终止程序并关闭",
  "closeUnknown": "无法确认进程状态",
  "panelAria": "终端",
  "toolbarAria": "终端标签页",
  "resizeAria": "调整终端面板高度",
  "open": "打开终端",
  "close": "关闭终端",
  "newTab": "新建终端",
  "closeTab": "关闭终端",
  "restartTab": "重启终端",
  "collapse": "收起终端面板",
  "dropToOpen": "松开以移到底部终端面板",
  "moveToRightPanel": "移到右侧面板",
  "moveToBottomPanel": "移到底部面板",
  "empty": "还没有终端，点击新建一个",
  "outputTruncated": "[后台较早的输出已截断，以下为最新输出]",
  "processExited": "[进程已退出]",
  "processExitedWithCode": "[进程已退出，退出码 {code}]"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("closeRunningTitle", "关闭正在运行的终端？"),
        ("closeRunningMessage", "以下标签页中仍有程序运行，关闭会终止这些程序："),
        ("closeRunningConfirm", "终止程序并关闭"),
        ("closeUnknown", "无法确认进程状态"),
        ("panelAria", "终端"),
        ("toolbarAria", "终端标签页"),
        ("resizeAria", "调整终端面板高度"),
        ("open", "打开终端"),
        ("close", "关闭终端"),
        ("newTab", "新建终端"),
        ("closeTab", "关闭终端"),
        ("restartTab", "重启终端"),
        ("collapse", "收起终端面板"),
        ("dropToOpen", "松开以移到底部终端面板"),
        ("moveToRightPanel", "移到右侧面板"),
        ("moveToBottomPanel", "移到底部面板"),
        ("empty", "还没有终端，点击新建一个"),
        ("outputTruncated", "[后台较早的输出已截断，以下为最新输出]"),
        ("processExited", "[进程已退出]"),
        ("processExitedWithCode", "[进程已退出，退出码 {code}]"),
    ]
}
