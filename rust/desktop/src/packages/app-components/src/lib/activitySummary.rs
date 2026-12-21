//! Port of `packages/app-components/src/lib/activitySummary.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashSet;

use serde_json::Value;

use crate::packages::app_components::src::chat::tool_calls::browserActivity::{
    browser_clause_provider, BrowserClauseOptions,
};
use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::BrowserToolContext;
use crate::packages::app_core::src::contracts::Translator;
use crate::packages::app_core::src::lib::activity_summary::{
    summarizeActivity as summarize_activity_base, summarizeLive as summarize_live_base, ActivitySummaryTool,
};
pub use crate::packages::app_core::src::lib::activity_summary::{
    ActivitySummary, ActivitySummaryItem, LiveSummary, SummaryClause, SummaryFragment,
};

pub use crate::packages::app_core::src::lib::activity_summary::ActivitySummaryTool as SummaryTool;

pub const TS_SOURCE: &str = "packages/app-components/src/lib/activitySummary.ts";
pub const TS_LINES: usize = 43;

pub const TS_FUNCTIONS: &[&str] = &["summarizeActivity", "summarizeLive"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ActivityBrowserOptions", "interface"),
    ("summarizeActivity", "function"),
    ("summarizeLive", "function"),
];

#[derive(Default)]
pub struct ActivityBrowserOptions {
    pub context_of: Option<Box<dyn Fn(&ActivitySummaryTool) -> Option<BrowserToolContext>>>,
    pub recovered: Option<HashSet<usize>>,
}

pub fn summarize_activity(
    t: &Translator<'_>,
    items: &[ActivitySummaryItem],
    duration_ms: Option<u64>,
    browser: Option<ActivityBrowserOptions>,
) -> ActivitySummary {
    let browser = browser.unwrap_or_default();
    let provider = browser_clause_provider(
        move |key: &str, params: Option<&Value>| -> String {
            let map = params.and_then(Value::as_object);
            t(key, map)
        },
        BrowserClauseOptions {
            context_of: browser.context_of,
            recovered: browser.recovered,
        },
    );
    summarize_activity_base(t, items, duration_ms, &[&provider])
}

pub fn summarize_live(
    t: &Translator<'_>,
    items: &[ActivitySummaryItem],
    current: Option<&ActivitySummaryItem>,
    browser: Option<ActivityBrowserOptions>,
) -> LiveSummary {
    let browser = browser.unwrap_or_default();
    let provider = browser_clause_provider(
        move |key: &str, params: Option<&Value>| -> String {
            let map = params.and_then(Value::as_object);
            t(key, map)
        },
        BrowserClauseOptions {
            context_of: browser.context_of,
            recovered: browser.recovered,
        },
    );
    summarize_live_base(t, items, current, &[&provider])
}