//! Port of `packages/app-components/src/chat/dock/SubagentGrid.vue` (234 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/dock/SubagentGrid.vue";
pub const TS_LINES: usize = 343;

pub const TS_FUNCTIONS: &[&str] = &["num", "modelEffortLabel", "canOpen", "openTargetId"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub tasks: Vec<Value>,
}

pub fn num(swarm_index: Option<usize>, fallback_index: usize) -> String {
    format!("{:02}", swarm_index.unwrap_or(fallback_index) + 1)
}

pub fn model_effort_label(
    model_display: Option<&str>,
    subagent_effort: Option<&str>,
) -> Option<String> {
    let parts: Vec<&str> = [model_display, subagent_effort]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub fn can_open(agent_id: Option<&str>, has_output: bool) -> bool {
    agent_id.is_some_and(|s| !s.is_empty()) || has_output
}

pub fn open_target_id<'a>(agent_id: Option<&'a str>, task_id: &'a str) -> &'a str {
    agent_id.filter(|s| !s.is_empty()).unwrap_or(task_id)
}

pub fn subagent_grid_row_el(
    index_label: String,
    title_el: AnyElement,
    meta: &str,
    model_effort: Option<String>,
    state_label: &str,
    duration: &str,
    th: Theme,
) -> Div {
    let is_running = state_label.eq_ignore_ascii_case("running") || state_label.contains("运行");
    let is_done = state_label.eq_ignore_ascii_case("done") || state_label.contains("完成");
    let is_cancelled = state_label.eq_ignore_ascii_case("cancelled") || state_label.contains("取消");
    let (icon_path, state_color, badge_bg, card_bg, border_color) = if is_running {
        ("kimi/thinking.svg", th.accent, th.selected_soft, th.selected_soft, th.accent)
    } else if is_done {
        ("kimi/circle-check.svg", th.success, th.success_soft, th.surface, th.line)
    } else if is_cancelled {
        ("kimi/stop.svg", th.muted, th.sunken, th.surface, th.line)
    } else {
        ("kimi/close.svg", th.danger, th.danger_soft, th.surface, th.line)
    };
    let mut heading = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w_0()
        .child(title_el);
    if !meta.is_empty() {
        heading = heading.child(
            div()
                .text_size(px(11.))
                .text_color(th.muted)
                .truncate()
                .child(meta.to_string()),
        );
    }
    let top = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .min_w_0()
        .child(
            div()
                .flex_none()
                .w(px(32.))
                .h(px(32.))
                .rounded(px(9.))
                .bg(badge_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(state_color)
                .child(index_label),
        )
        .child(heading);
    let mut foot = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(11.));
    if let Some(me) = model_effort.filter(|s| !s.is_empty()) {
        foot = foot.child(
            div()
                .flex_none()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(5.))
                .bg(th.sunken)
                .text_color(th.muted)
                .truncate()
                .child(me),
        );
    } else {
        foot = foot.child(div());
    }
    let mut status = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .flex_none()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_color(state_color)
                .child(svg().path(icon_path).size(px(13.)).text_color(state_color))
                .child(state_label.to_string()),
        );
    if !duration.is_empty() {
        status = status.child(
            div()
                .flex()
                .items_center()
                .gap(px(3.))
                .text_color(th.faint)
                .child(svg().path("kimi/clock.svg").size(px(12.)).text_color(th.faint))
                .child(duration.to_string()),
        );
    }
    foot = foot.child(status);
    div()
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(8.))
        .min_h(px(71.))
        .p(px(10.))
        .rounded(px(11.))
        .border_1()
        .border_color(border_color)
        .bg(card_bg)
        .child(top)
        .child(foot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_card_index_model_effort_and_open_target() {
        assert_eq!(num(None, 0), "01");
        assert_eq!(num(Some(9), 0), "10");
        assert_eq!(
            model_effort_label(Some("K2"), Some("high")),
            Some("K2 · high".into())
        );
        assert_eq!(model_effort_label(None, None), None);
        assert!(can_open(Some("a1"), false));
        assert!(can_open(None, true));
        assert!(!can_open(None, false));
        assert_eq!(open_target_id(Some("a1"), "t1"), "a1");
        assert_eq!(open_target_id(None, "t1"), "t1");
    }
}
