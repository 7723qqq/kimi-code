//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserRetryRun.vue` (110 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::chatTurnRendering::ActivityItem;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserRetryRun.vue";
pub const TS_LINES: usize = 110;

pub const TS_FUNCTIONS: &[&str] = &["attemptKey", "toolAttemptCount", "openStateKey"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub item: Value,
    pub mobile: bool,
}

pub fn open_state_key(tool_id: &str) -> String {
    format!("tool:{tool_id}:retries-open")
}

pub fn attempt_key(attempt: &ActivityItem) -> String {
    match attempt {
        ActivityItem::Tool { tool, source_index, .. } => {
            if !tool.id.is_empty() {
                format!("tool-{}", tool.id)
            } else {
                format!("tool-{source_index}")
            }
        }
        ActivityItem::Thinking { source_index, .. } => format!("thinking-{source_index}"),
    }
}

pub fn tool_attempt_count(attempts: &[ActivityItem]) -> usize {
    attempts
        .iter()
        .filter(|a| matches!(a, ActivityItem::Tool { .. }))
        .count()
}

pub fn browser_retry_run_el(attempts: &[ActivityItem], open: bool, th: Theme) -> Div {
    let count = tool_attempt_count(attempts);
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
                .text_size(px(11.))
                .text_color(th.faint)
                .child(if open { "▾" } else { "▸" })
                .child(format!("{count} attempts")),
        );
    if open {
        let mut list = div().pl(px(12.)).flex().flex_col().gap(px(2.));
        for item in attempts {
            list = list.child(div().text_size(px(11.)).text_color(th.muted).child(attempt_key(item)));
        }
        root = root.child(list);
    }
    root
}

fn attempt_state(attempt_key_str: &str) -> String {
    format!("retry:{attempt_key_str}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::client::types::ToolCall;

    #[core::prelude::v1::test]
    fn builds_attempt_keys_and_counts_tool_attempts() {
        let mut tool = ToolCall::default();
        tool.id = "t9".into();
        let items = vec![
            ActivityItem::Thinking {
                thinking: "retry".into(),
                started_at: None,
                duration_ms: None,
                source_index: 1,
                debug: None,
            },
            ActivityItem::Tool { tool, source_index: 2, debug: None },
        ];
        assert_eq!(attempt_key(&items[0]), "thinking-1");
        assert_eq!(attempt_key(&items[1]), "tool-t9");
        assert_eq!(tool_attempt_count(&items), 1);
        assert_eq!(open_state_key("t9"), "tool:t9:retries-open");
    }
}
