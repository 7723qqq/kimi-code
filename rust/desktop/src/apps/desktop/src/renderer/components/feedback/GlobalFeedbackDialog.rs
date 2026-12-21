//! Port of `apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.vue` (398 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.vue";
pub const TS_LINES: usize = 398;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Submission", "type"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackDraft {
    pub sessionId: String,
    pub uploadSessionId: String,
    pub category: Value,
    pub description: String,
    pub contact: String,
    pub initialContact: String,
    pub media: Vec<Value>,
    pub includeDiagnostics: bool,
}
pub type Submission = Value;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub target: Value,
}
