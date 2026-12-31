//! Port of `packages/app-components/src/chat/ActivityRun.vue` (395 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chat::historyState::HistoryStateStore;
use crate::packages::app_components::src::chat::tool_calls::browserRetries::{
    fold_browser_retries, ActivityRunItem, BrowserRetryFold,
};
use crate::packages::app_components::src::chat::tool_calls::browserToolPresentation::{
    browser_tool_failed, browser_tool_source_from_tool_call, BrowserToolContext,
};
use crate::packages::app_components::src::chat::useAnimatedFoldBody::AnimatedFoldBody;
use crate::packages::app_components::src::chatTurnRendering::{iso_ms, tool_stack_key, ActivityItem, ToolStackItem};
use crate::packages::app_components::src::lib::activitySummary::{
    summarize_activity, summarize_live, ActivityBrowserOptions, ActivitySummary,
    ActivitySummaryItem, LiveSummary, SummaryClause, SummaryFragment,
};
use crate::packages::app_core::src::client::types::ToolCall;
use crate::packages::app_core::src::contracts::Translator;
use crate::packages::app_core::src::lib::activity_summary::ActivitySummaryTool;
use crate::packages::app_core::src::lib::format_duration::format_duration_default;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/ActivityRun.vue";
pub const TS_LINES: usize = 395;

pub const TS_FUNCTIONS: &[&str] = &[
    "currentItem",
    "runStatus",
    "seededStartMs",
    "toggle",
    "displayClauses",
    "plainTitle",
    "itemKey",
    "isThinkingStreaming",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub items: Vec<Value>,
    pub mobile: bool,
    pub live: bool,
    pub streaming: bool,
    pub forceOpen: bool,
    pub resolveFilePath: Value,
    pub resolveImage: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityRunStatus {
    Running,
    Error,
    Done,
}

impl ActivityRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Error => "error",
            Self::Done => "done",
        }
    }
}

pub fn activity_run_el(
    title: &str,
    status: ActivityRunStatus,
    open: bool,
    th: Theme,
    body: Option<AnyElement>,
) -> Div {
    let dot_color = match status {
        ActivityRunStatus::Running => th.accent,
        ActivityRunStatus::Error => th.danger,
        ActivityRunStatus::Done => th.faint,
    };
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(dot_color))
                .child(div().flex_1().min_w_0().truncate().text_color(th.muted).child(title.to_string()))
                .child(div().text_color(th.faint).child(if open { "▾" } else { "▸" })),
        );
    if open {
        if let Some(b) = body {
            root = root.child(div().pl(px(12.)).child(b));
        }
    }
    root
}

pub fn current_item<'a>(items: &'a [ActivityItem], streaming: bool) -> Option<&'a ActivityItem> {
    if streaming {
        if let Some(last) = items.last() {
            if matches!(last, ActivityItem::Thinking { .. }) {
                return Some(last);
            }
        }
    }
    for item in items.iter().rev() {
        if let ActivityItem::Tool { tool, .. } = item {
            if tool.status == "running" {
                return Some(item);
            }
        }
    }
    None
}

pub fn seeded_start_ms(items: &[ActivityItem]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for item in items {
        if let ActivityItem::Thinking { started_at: Some(ts), .. } = item {
            if let Some(ms) = iso_ms(Some(ts.as_str())) {
                if ms.is_finite() && best.is_none_or(|b| ms < b) {
                    best = Some(ms);
                }
            }
        }
    }
    best
}

pub fn item_key(item: &ActivityRunItem) -> String {
    match item {
        ActivityRunItem::Retry(retry) => {
            let stack = ToolStackItem {
                tool: retry.tool.clone(),
                source_index: retry.source_index,
            };
            format!("retry-{}", tool_stack_key(&stack))
        }
        ActivityRunItem::Item(ActivityItem::Tool { tool, source_index, .. }) => {
            let stack = ToolStackItem {
                tool: tool.clone(),
                source_index: *source_index,
            };
            tool_stack_key(&stack)
        }
        ActivityRunItem::Item(ActivityItem::Thinking { source_index, .. }) => {
            format!("thinking-{source_index}")
        }
    }
}

pub fn is_thinking_streaming(
    item: &ActivityRunItem,
    streaming: bool,
    last_source_index: Option<i64>,
) -> bool {
    streaming
        && matches!(
            item,
            ActivityRunItem::Item(ActivityItem::Thinking {
                duration_ms: None,
                source_index,
                ..
            }) if Some(*source_index) == last_source_index
        )
}

pub fn frag_class(tone: &str) -> Option<&'static str> {
    if tone == "faint" {
        Some("ar-faint")
    } else {
        None
    }
}

pub fn to_summary_item(item: &ActivityItem) -> ActivitySummaryItem {
    match item {
        ActivityItem::Thinking { .. } => ActivitySummaryItem::Thinking,
        ActivityItem::Tool { tool, .. } => ActivitySummaryItem::Tool(ActivitySummaryTool {
            name: tool.name.clone(),
            arg: tool.arg.clone(),
            status: tool.status.clone(),
            id: Some(tool.id.clone()),
            output: Some(tool.output.clone()),
        }),
    }
}

pub fn run_status(
    items: &[ActivityItem],
    folded: &BrowserRetryFold,
    live: bool,
    streaming: bool,
) -> ActivityRunStatus {
    if live || streaming {
        return ActivityRunStatus::Running;
    }
    for item in items {
        if let ActivityItem::Tool { tool, .. } = item {
            if tool.status == "running" {
                return ActivityRunStatus::Running;
            }
        }
    }
    for (idx, item) in items.iter().enumerate() {
        if let ActivityItem::Tool { tool, .. } = item {
            if browser_tool_failed(&browser_tool_source_from_tool_call(tool))
                && !folded.recovered.contains(&idx)
            {
                return ActivityRunStatus::Error;
            }
        }
    }
    ActivityRunStatus::Done
}

pub fn open_key(items: &[ActivityItem]) -> String {
    match items.first() {
        Some(first) => format!("activity:{}", item_key(&ActivityRunItem::Item(first.clone()))),
        None => "activity:".to_string(),
    }
}

pub struct ActivityRunState {
    pub open_key: String,
    pub duration_key: String,
    pub open: bool,
    pub status: ActivityRunStatus,
    pub started_ms: Option<f64>,
    pub settled_duration_ms: Option<f64>,
    pub now_ms: f64,
    pub fold_body: AnimatedFoldBody,
}

impl ActivityRunState {
    pub fn new(
        items: &[ActivityItem],
        live: bool,
        streaming: bool,
        force_open: bool,
        activity_run_folding: bool,
        now_ms: f64,
        context_of: &dyn Fn(&ToolCall) -> Option<BrowserToolContext>,
        history_state: Option<&dyn HistoryStateStore>,
    ) -> Self {
        let folded = fold_browser_retries(items, context_of);
        let status = run_status(items, &folded, live, streaming);
        let key = open_key(items);
        let duration_key = format!("{key}:duration");
        let open = history_state
            .filter(|s| s.has(&key))
            .and_then(|s| s.get(&key).as_bool())
            .unwrap_or(status == ActivityRunStatus::Running);
        let settled_duration_ms = history_state
            .filter(|s| s.has(&duration_key))
            .and_then(|s| s.get(&duration_key).as_f64());
        let started_ms = if status == ActivityRunStatus::Running {
            Some(seeded_start_ms(items).unwrap_or(now_ms))
        } else {
            None
        };
        let effective_open = force_open || !activity_run_folding || open;
        Self {
            open_key: key,
            duration_key,
            open,
            status,
            started_ms,
            settled_duration_ms,
            now_ms,
            fold_body: AnimatedFoldBody::new(effective_open),
        }
    }

    pub fn effective_open(&self, force_open: bool, activity_run_folding: bool) -> bool {
        force_open || !activity_run_folding || self.open
    }

    pub fn show_head(force_open: bool, activity_run_folding: bool) -> bool {
        force_open || activity_run_folding
    }

    pub fn show_live(&self, force_open: bool) -> bool {
        self.status == ActivityRunStatus::Running && !force_open
    }

    pub fn on_status_change(
        &mut self,
        next: ActivityRunStatus,
        items: &[ActivityItem],
        now_ms: f64,
        force_open: bool,
        activity_run_folding: bool,
        history_state: Option<&mut dyn HistoryStateStore>,
    ) {
        let prev = self.status;
        self.status = next;
        self.now_ms = now_ms;
        if next == ActivityRunStatus::Running {
            if prev != ActivityRunStatus::Running {
                self.open = true;
            }
            if self.started_ms.is_none() {
                self.started_ms = Some(seeded_start_ms(items).unwrap_or(now_ms));
            }
            self.settled_duration_ms = None;
        } else if prev == ActivityRunStatus::Running {
            self.open = false;
            if let Some(start) = self.started_ms.take() {
                self.settled_duration_ms = Some((now_ms - start).max(0.0));
            }
        }
        if let Some(store) = history_state {
            store.set(&self.open_key, &Value::Bool(self.open));
            if let Some(dur) = self.settled_duration_ms {
                store.set(&self.duration_key, &Value::from(dur));
            }
        }
        self.fold_body
            .set_effective_open(self.effective_open(force_open, activity_run_folding));
    }

    pub fn toggle(
        &mut self,
        force_open: bool,
        activity_run_folding: bool,
        streaming: bool,
        history_state: Option<&mut dyn HistoryStateStore>,
    ) -> bool {
        if force_open {
            return false;
        }
        self.open = !self.open;
        if let Some(store) = history_state {
            store.set(&self.open_key, &Value::Bool(self.open));
        }
        self.fold_body
            .set_effective_open(self.effective_open(force_open, activity_run_folding));
        !streaming
    }

    pub fn elapsed_label(&self, locale: &str) -> String {
        if self.status != ActivityRunStatus::Running {
            return String::new();
        }
        match self.started_ms {
            Some(start) => format_duration_default(self.now_ms - start, locale),
            None => String::new(),
        }
    }

    pub fn display_clauses(
        &self,
        t: &Translator<'_>,
        items: &[ActivityItem],
        streaming: bool,
        locale: &str,
        browser_recovered: Option<std::collections::HashSet<usize>>,
    ) -> (Vec<SummaryClause>, String) {
        let summary_items: Vec<ActivitySummaryItem> = items.iter().map(to_summary_item).collect();
        let browser = Some(ActivityBrowserOptions {
            context_of: None,
            recovered: browser_recovered,
        });
        if self.status != ActivityRunStatus::Running {
            let settled: ActivitySummary = summarize_activity(
                t,
                &summary_items,
                self.settled_duration_ms.map(|d| d.max(0.0) as u64),
                browser,
            );
            let plain = [Some(settled.plain.as_str()), settled.detail.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            return (settled.clauses, plain);
        }
        let current = current_item(items, streaming).map(to_summary_item);
        let live: LiveSummary = summarize_live(t, &summary_items, current.as_ref(), browser);
        let elapsed = self.elapsed_label(locale);
        let mut clauses = Vec::new();
        if let Some(cur) = live.current {
            clauses.push(cur);
        }
        clauses.extend(live.done);
        if !elapsed.is_empty() {
            clauses.push(SummaryClause {
                fragments: vec![SummaryFragment {
                    text: elapsed.clone(),
                    tone: "faint".to_string(),
                }],
                title: None,
            });
        }
        let summary = [live.plain.as_str(), elapsed.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let plain = [Some(summary.as_str()), live.detail.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        (clauses, plain)
    }

    pub fn plain_title(&self, summary: &str, detail: Option<&str>) -> String {
        match detail.filter(|s| !s.is_empty()) {
            Some(d) if !summary.is_empty() => format!("{summary} · {d}"),
            Some(d) => d.to_string(),
            None => summary.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_status_keys_toggle_and_elapsed_label() {
        let mut tool = ToolCall::default();
        tool.id = "t1".into();
        tool.name = "read".into();
        tool.status = "running".into();
        let items = vec![
            ActivityItem::Thinking {
                thinking: "check".into(),
                started_at: Some("2026-01-01T00:00:00.000Z".into()),
                duration_ms: None,
                source_index: 0,
                debug: None,
            },
            ActivityItem::Tool { tool, source_index: 1, debug: None },
        ];
        let mut state = ActivityRunState::new(
            &items,
            true,
            false,
            false,
            true,
            1_767_225_605_000.0,
            &|_| None,
            None,
        );
        assert_eq!(state.status, ActivityRunStatus::Running);
        assert_eq!(state.open_key, "activity:thinking-0");
        assert!(state.show_live(false));
        assert!(!state.elapsed_label("en").is_empty());
        assert!(state.toggle(false, true, false, None));
        assert!(!state.open);

        state.on_status_change(
            ActivityRunStatus::Done,
            &items,
            1_767_225_610_000.0,
            false,
            true,
            None,
        );
        assert_eq!(state.settled_duration_ms, Some(10_000.0));
        assert_eq!(frag_class("faint"), Some("ar-faint"));
    }
}
