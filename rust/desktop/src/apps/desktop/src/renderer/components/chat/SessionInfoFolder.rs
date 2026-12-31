//! Port of `apps/desktop/src/renderer/components/chat/SessionInfoFolder.vue` (203 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/chat/SessionInfoFolder.vue";
pub const TS_LINES: usize = 203;

pub const TS_FUNCTIONS: &[&str] = &[
    "normalizedPrState",
    "prStateClass",
    "prStateLabel",
    "openDiffTelemetry",
    "openPrTelemetry",
    "isBranchTruncated",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub row: Value,
    pub showPrimaryBadge: bool,
    pub ownWorktree: bool,
}

pub fn normalized_pr_state(state: &str) -> String {
    state.trim().to_ascii_lowercase().replace('_', "-")
}

pub fn pr_state_label(state: &str) -> &'static str {
    match normalized_pr_state(state).as_str() {
        "open" => "Open",
        "closed" => "Closed",
        "merged" => "Merged",
        "draft" => "Draft",
        _ => "Unknown",
    }
}

pub fn pr_state_class(state: &str) -> String {
    let normalized = normalized_pr_state(state);
    if matches!(normalized.as_str(), "open" | "closed" | "merged" | "draft") {
        format!("pr-{normalized}")
    } else {
        "pr-unknown".to_string()
    }
}

pub fn is_branch_truncated(scroll_width: f64, client_width: f64) -> bool {
    scroll_width > client_width
}

pub fn toggle_expanded(expanded: &mut bool) {
    *expanded = !*expanded;
}

pub fn update_branch_truncated(branch_truncated: &mut bool, scroll_width: f64, client_width: f64) {
    *branch_truncated = is_branch_truncated(scroll_width, client_width);
}

pub fn open_diff(own_worktree: bool, path: &str) -> (Option<(&'static str, Value)>, String) {
    (open_diff_telemetry(own_worktree), path.to_string())
}

pub fn open_pr(own_worktree: bool, url: &str) -> ((&'static str, Value), String) {
    (open_pr_telemetry(own_worktree, url), url.to_string())
}

pub fn session_info_folder_el(path: &str, branch: Option<&str>, pr_state: Option<&str>, th: Theme) -> Div {
    let mut row = div()
        .rounded(px(8.))
        .bg(th.sunken)
        .px(px(10.))
        .py(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_size(px(12.)).text_color(th.text).truncate().child(path.to_string()));
    if let Some(b) = branch.filter(|s| !s.is_empty()) {
        row = row.child(div().text_size(px(11.)).text_color(th.faint).child(b.to_string()));
    }
    if let Some(st) = pr_state.filter(|s| !s.is_empty()) {
        row = row.child(div().text_size(px(11.)).text_color(th.accent).child(pr_state_label(st)));
    }
    row
}

pub fn open_diff_telemetry(own_worktree: bool) -> Option<(&'static str, Value)> {
    own_worktree.then(|| {
        (
            "worktree_artifact_opened",
            json!({ "target": "changes", "source": "info_panel", "outcome": "ok" }),
        )
    })
}

pub fn open_pr_telemetry(own_worktree: bool, url: &str) -> (&'static str, Value) {
    let outcome = if url.is_empty() { "error" } else { "ok" };
    if own_worktree {
        (
            "worktree_artifact_opened",
            json!({ "target": "pr", "source": "info_panel", "outcome": outcome }),
        )
    } else {
        ("session_menu_action", json!({ "action": "openPr" }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_pr_states_and_emits_telemetry() {
        assert_eq!(pr_state_label(" Merged "), "Merged");
        assert_eq!(pr_state_class("OPEN"), "pr-open");
        assert_eq!(pr_state_label("weird_state"), "Unknown");
        assert_eq!(pr_state_class("weird_state"), "pr-unknown");
        assert!(is_branch_truncated(120.0, 100.0));
        assert!(!is_branch_truncated(100.0, 100.0));
        assert!(open_diff_telemetry(false).is_none());
        assert_eq!(open_diff_telemetry(true).unwrap().0, "worktree_artifact_opened");
        assert_eq!(open_pr_telemetry(true, "").1["outcome"], "error");
        assert_eq!(open_pr_telemetry(false, "https://github.com/a/b/pull/1").0, "session_menu_action");
    }
}
