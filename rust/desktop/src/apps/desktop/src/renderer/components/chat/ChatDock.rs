//! Port of `apps/desktop/src/renderer/components/chat/ChatDock.vue` (990 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/ChatDock.vue";
pub const TS_LINES: usize = 990;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub interruptArmed: bool,
    pub sessionPlans: Value,
    pub dockPanel: String,
    pub bashTasks: Vec<Value>,
    pub subagentTasks: Vec<Value>,
    pub bashRunning: f64,
    pub subagentRunning: f64,
    pub todoDoneCount: f64,
    pub hasDockWork: bool,
    pub todos: Vec<Value>,
    pub pendingQuestion: Value,
    pub questionBusyKind: String,
    pub pendingApproval: Value,
    pub approvalBusy: bool,
    pub mobile: bool,
    pub statusNote: String,
    pub sessionSubmitBlockedReason: String,
    pub sessionSubmitBlockedTooltip: String,
    pub beforeSubmit: Value,
    pub deferSubmitReset: bool,
    pub onCaptureScreenshot: Value,
    pub screenshotShortcutKeys: Vec<String>,
    pub screenshotShortcutUnavailable: bool,
    pub screenshotShortcutFailureReason: Value,
    pub onConfigureScreenshotShortcut: Value,
}
