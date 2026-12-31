//! Mirror of `packages/app-i18n/src/locales/en/tasks.ts` (locale data, 34 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/tasks.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r####"{
  "copy": "Copy",
  "fieldOutput": "Output",
  "copied": "Copied",
  "stop": "stop",
  "workbar": "Session work",
  "dockTasks": "Background tasks",
  "dockBash": "Bash",
  "dockSubagent": "Background Agent",
  "dockAgentShort": "Agent",
  "todoProgressTitle": "Progress",
  "countRunning": "{count} running",
  "countDone": "{count} done",
  "countFailed": "{count} failed",
  "countStopped": "{count} stopped",
  "countPending": "{count} pending",
  "countInProgress": "{count} in progress",
  "stateDone": "Done",
  "stateFail": "Failed",
  "stateCancelled": "Stopped",
  "running": "running",
  "closePanel": "Close panel",
  "openPanel": "Open in the side panel",
  "timingRunning": "Running · {time}",
  "timingDone": "Done · {time}",
  "emptyTasks": "No background tasks running",
  "emptyTodo": "No todos yet",
  "openDetail": "Open",
  "toBackground": "To background",
  "collapse": "Collapse",
  "expand": "Expand",
  "transcriptLoadError": "Failed to load this sub agent’s conversation.",
  "promptLabel": "Task prompt",
  "copyCommand": "Copy command",
  "copyOutput": "Copy output"
}"####).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("copy", "Copy"),
        ("fieldOutput", "Output"),
        ("copied", "Copied"),
        ("stop", "stop"),
        ("workbar", "Session work"),
        ("dockTasks", "Background tasks"),
        ("dockBash", "Bash"),
        ("dockSubagent", "Background Agent"),
        ("dockAgentShort", "Agent"),
        ("todoProgressTitle", "Progress"),
        ("countRunning", "{count} running"),
        ("countDone", "{count} done"),
        ("countFailed", "{count} failed"),
        ("countStopped", "{count} stopped"),
        ("countPending", "{count} pending"),
        ("countInProgress", "{count} in progress"),
        ("stateDone", "Done"),
        ("stateFail", "Failed"),
        ("stateCancelled", "Stopped"),
        ("running", "running"),
        ("closePanel", "Close panel"),
        ("openPanel", "Open in the side panel"),
        ("timingRunning", "Running · {time}"),
        ("timingDone", "Done · {time}"),
        ("emptyTasks", "No background tasks running"),
        ("emptyTodo", "No todos yet"),
        ("openDetail", "Open"),
        ("toBackground", "To background"),
        ("collapse", "Collapse"),
        ("expand", "Expand"),
        ("transcriptLoadError", "Failed to load this sub agent’s conversation."),
        ("promptLabel", "Task prompt"),
        ("copyCommand", "Copy command"),
        ("copyOutput", "Copy output"),
    ]
}
