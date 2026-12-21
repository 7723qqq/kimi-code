//! Mirror of `packages/app-i18n/src/locales/en/approval.ts` (locale data, 39 leaf entries).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-i18n/src/locales/en/approval.ts";

/// Nested locale tree exactly as exported by the TS module.
pub fn locale_tree() -> Value {
    serde_json::from_str(r###"{
  "browserDetails": "Action parameters",
  "allowOp": "Allow Kimi Code to {verb} {name}",
  "opVerb": {
    "read": "read",
    "grep": "search",
    "glob": "find",
    "edit": "edit",
    "write": "write",
    "delete": "delete"
  },
  "field": {
    "op": "Operation: {value}",
    "tool": "Tool: {value}",
    "base": "Base: {value}",
    "cwd": "Working directory: {value}"
  },
  "title": {
    "browser": "Browser action",
    "shell": "Run command?",
    "diff": "Apply changes?",
    "file": "Write file?",
    "fileop": "File operation?",
    "url": "Fetch URL?",
    "search": "Search?",
    "invocation": "Invoke?",
    "todo": "Update todo?",
    "plan_review": "Ready to build with this plan?",
    "generic": "Approve action?"
  },
  "subagentBadge": "sub agent · {name}",
  "danger": "Danger: {detail}",
  "searchQueryLabel": "query",
  "searchScope": "scope: {scope}",
  "feedbackPlaceholder": "Explain why you are rejecting…",
  "approve": "Approve",
  "approveSession": "Approve for session",
  "reject": "Reject",
  "feedback": "Feedback",
  "feedbackSubmit": "Reject with feedback",
  "feedbackCancel": "Cancel",
  "approvePlan": "Approve plan",
  "revise": "Revise",
  "rejectAndExit": "Reject and Exit",
  "expandPlan": "Expand",
  "collapsePlan": "Collapse"
}"###).unwrap_or(Value::Null)
}

/// Flattened `dotted.key -> text` entries.
pub fn locale_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("browserDetails", "Action parameters"),
        ("allowOp", "Allow Kimi Code to {verb} {name}"),
        ("opVerb.read", "read"),
        ("opVerb.grep", "search"),
        ("opVerb.glob", "find"),
        ("opVerb.edit", "edit"),
        ("opVerb.write", "write"),
        ("opVerb.delete", "delete"),
        ("field.op", "Operation: {value}"),
        ("field.tool", "Tool: {value}"),
        ("field.base", "Base: {value}"),
        ("field.cwd", "Working directory: {value}"),
        ("title.browser", "Browser action"),
        ("title.shell", "Run command?"),
        ("title.diff", "Apply changes?"),
        ("title.file", "Write file?"),
        ("title.fileop", "File operation?"),
        ("title.url", "Fetch URL?"),
        ("title.search", "Search?"),
        ("title.invocation", "Invoke?"),
        ("title.todo", "Update todo?"),
        ("title.plan_review", "Ready to build with this plan?"),
        ("title.generic", "Approve action?"),
        ("subagentBadge", "sub agent · {name}"),
        ("danger", "Danger: {detail}"),
        ("searchQueryLabel", "query"),
        ("searchScope", "scope: {scope}"),
        ("feedbackPlaceholder", "Explain why you are rejecting…"),
        ("approve", "Approve"),
        ("approveSession", "Approve for session"),
        ("reject", "Reject"),
        ("feedback", "Feedback"),
        ("feedbackSubmit", "Reject with feedback"),
        ("feedbackCancel", "Cancel"),
        ("approvePlan", "Approve plan"),
        ("revise", "Revise"),
        ("rejectAndExit", "Reject and Exit"),
        ("expandPlan", "Expand"),
        ("collapsePlan", "Collapse"),
    ]
}
