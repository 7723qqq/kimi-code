//! Port of `packages/app-components/src/chat/dock/TasksPane.vue` (233 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/TasksPane.vue";
pub const TS_LINES: usize = 233;

pub const TS_FUNCTIONS: &[&str] = &["hasDetail", "isClickable", "taskModel", "taskEffort", "openTargetId"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tasks: Vec<Value>,
}

pub fn has_detail(has_output: bool, meta: Option<&str>) -> bool {
    has_output || meta.is_some_and(|s| !s.is_empty())
}

pub fn is_clickable(kind: &str, has_output: bool, meta: Option<&str>) -> bool {
    kind == "subagent" || kind == "tool" || has_detail(has_output, meta)
}

pub fn task_model<'a>(kind: &str, model_display: Option<&'a str>) -> Option<&'a str> {
    (kind == "subagent").then_some(model_display).flatten()
}

pub fn task_effort<'a>(kind: &str, effort: Option<&'a str>) -> Option<&'a str> {
    (kind == "subagent").then_some(effort).flatten()
}

pub fn open_target_id<'a>(agent_id: Option<&'a str>, task_id: &'a str) -> &'a str {
    agent_id.filter(|s| !s.is_empty()).unwrap_or(task_id)
}

pub fn tasks_pane_row_el(
    state_label: &str,
    failed: bool,
    title_el: AnyElement,
    meta: &str,
    duration: &str,
    th: Theme,
) -> Div {
    let is_running = state_label.eq_ignore_ascii_case("running") || state_label.contains("运行");
    let is_done = state_label.eq_ignore_ascii_case("done") || state_label.contains("完成");
    let is_cancelled = state_label.eq_ignore_ascii_case("cancelled") || state_label.contains("取消");
    let (icon_path, state_color) = if failed {
        ("kimi/close.svg", th.danger)
    } else if is_running {
        ("kimi/thinking.svg", th.accent)
    } else if is_done {
        ("kimi/circle-check.svg", th.success)
    } else if is_cancelled {
        ("kimi/stop.svg", th.muted)
    } else {
        ("kimi/circle-empty.svg", th.muted)
    };
    let mut row = div()
        .flex()
        .flex_row()
        .gap(px(8.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .text_size(px(12.))
        .items_center()
        .min_w_0()
        .hover(move |s| s.bg(th.hover))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_color(state_color)
                .child(svg().path(icon_path).size(px(13.)).text_color(state_color))
                .child(state_label.to_string()),
        )
        .child(
            div()
                .flex_none()
                .min_w_0()
                .text_color(if failed { th.danger } else { th.text })
                .child(title_el),
        );
    if !meta.is_empty() {
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(th.muted)
                .child(meta.to_string()),
        );
    } else {
        row = row.child(div().flex_1());
    }
    if !duration.is_empty() {
        row = row.child(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(th.faint)
                .child(duration.to_string()),
        );
    }
    row
}

fn handle_click(clickable: bool, agent_id: Option<&str>, id: &str) -> Option<String> {
    if !clickable {
        return None;
    }
    Some(agent_id.unwrap_or(id).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn gates_clickability_and_subagent_model_effort() {
        assert!(is_clickable("subagent", false, None));
        assert!(is_clickable("tool", false, None));
        assert!(is_clickable("bash", true, None));
        assert!(!is_clickable("bash", false, Some("")));
        assert_eq!(task_model("subagent", Some("K2")), Some("K2"));
        assert_eq!(task_model("bash", Some("K2")), None);
        assert_eq!(task_effort("subagent", Some("low")), Some("low"));
        assert_eq!(task_effort("tool", Some("low")), None);
    }
}
