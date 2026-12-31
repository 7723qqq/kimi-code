//! Mirror of `packages/app-i18n/src/locales/zh/tasks.ts` (locale data, 34 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/zh/tasks.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "copy": "复制",
  "fieldOutput": "输出",
  "copied": "已复制",
  "stop": "停止",
  "workbar": "会话任务",
  "dockTasks": "后台任务",
  "dockBash": "Bash",
  "dockSubagent": "后台子代理",
  "dockAgentShort": "子代理",
  "todoProgressTitle": "待办",
  "countRunning": "{count} 项运行中",
  "countDone": "{count} 项已完成",
  "countFailed": "{count} 项失败",
  "countStopped": "{count} 项已停止",
  "countPending": "{count} 项待处理",
  "countInProgress": "{count} 项进行中",
  "stateDone": "完成",
  "stateFail": "失败",
  "stateCancelled": "已停止",
  "running": "运行中",
  "closePanel": "关闭面板",
  "openPanel": "在侧边栏打开",
  "timingRunning": "运行中 · {time}",
  "timingDone": "完成 · {time}",
  "emptyTasks": "暂无后台任务",
  "emptyTodo": "暂无待办事项",
  "openDetail": "查看",
  "toBackground": "转后台",
  "collapse": "折叠",
  "expand": "展开",
  "transcriptLoadError": "无法加载这个子 Agent 的对话。",
  "promptLabel": "任务指令",
  "copyCommand": "复制命令",
  "copyOutput": "复制输出"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("copy", "复制"),
        ("fieldOutput", "输出"),
        ("copied", "已复制"),
        ("stop", "停止"),
        ("workbar", "会话任务"),
        ("dockTasks", "后台任务"),
        ("dockBash", "Bash"),
        ("dockSubagent", "后台子代理"),
        ("dockAgentShort", "子代理"),
        ("todoProgressTitle", "待办"),
        ("countRunning", "{count} 项运行中"),
        ("countDone", "{count} 项已完成"),
        ("countFailed", "{count} 项失败"),
        ("countStopped", "{count} 项已停止"),
        ("countPending", "{count} 项待处理"),
        ("countInProgress", "{count} 项进行中"),
        ("stateDone", "完成"),
        ("stateFail", "失败"),
        ("stateCancelled", "已停止"),
        ("running", "运行中"),
        ("closePanel", "关闭面板"),
        ("openPanel", "在侧边栏打开"),
        ("timingRunning", "运行中 · {time}"),
        ("timingDone", "完成 · {time}"),
        ("emptyTasks", "暂无后台任务"),
        ("emptyTodo", "暂无待办事项"),
        ("openDetail", "查看"),
        ("toBackground", "转后台"),
        ("collapse", "折叠"),
        ("expand", "展开"),
        ("transcriptLoadError", "无法加载这个子 Agent 的对话。"),
        ("promptLabel", "任务指令"),
        ("copyCommand", "复制命令"),
        ("copyOutput", "复制输出"),
    ]
}
