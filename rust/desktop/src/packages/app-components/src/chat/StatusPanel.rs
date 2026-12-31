//! Port of `packages/app-components/src/chat/StatusPanel.vue` (223 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::formatTokens::format_tokens;
use crate::packages::app_core::src::lib::model_thinking::{
    commit_thinking_level, effort_label, thinking_availability, thinking_segments,
};
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/StatusPanel.vue";
pub const TS_LINES: usize = 223;

pub const TS_FUNCTIONS: &[&str] = &[
    "thinkingAvailability",
    "thinkingSegments",
    "activeThinkingSegment",
    "setThinkingSegment",
    "pct",
    "contextValue",
    "permLabel",
    "permColor",
    "costText",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub status: Value,
    pub sessionId: String,
    pub thinking: String,
    pub model: Value,
    pub planMode: bool,
    pub swarmMode: bool,
    pub towerMode: bool,
    pub towerEnabled: bool,
    pub costUsd: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThinkingOption {
    pub value: String,
    pub label: String,
}

pub fn status_panel_el(rows: &[(String, String)], th: Theme) -> Div {
    let mut panel = div()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(6.));
    for (k, v) in rows {
        panel = panel.child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .text_size(px(12.))
                .child(div().text_color(th.muted).child(k.clone()))
                .child(div().text_color(th.text).child(v.clone())),
        );
    }
    panel
}

pub fn thinking_options(caps: &[String], adaptive: bool, has_model: bool, efforts: &[String]) -> (&'static str, Vec<ThinkingOption>) {
    let availability = thinking_availability(caps, adaptive, has_model);
    let options = thinking_segments(efforts, availability)
        .into_iter()
        .map(|seg| ThinkingOption { label: effort_label(&seg), value: seg })
        .collect();
    (availability, options)
}

pub fn active_thinking_segment<'a>(segments: &[String], thinking: &'a str) -> &'a str {
    if segments.iter().any(|s| s == thinking) {
        thinking
    } else {
        ""
    }
}

pub fn commit_segment(draft: &str, default_level: &str) -> String {
    commit_thinking_level(draft, default_level)
}

pub fn context_pct(ctx_used: f64, ctx_max: f64) -> u32 {
    if ctx_max <= 0.0 {
        return 0;
    }
    ((ctx_used / ctx_max) * 100.0).ceil().clamp(0.0, 100.0) as u32
}

pub fn context_value(ctx_used: f64, ctx_max: f64) -> String {
    if ctx_max <= 0.0 {
        return tr_en("status.statusNone");
    }
    let pct = context_pct(ctx_used, ctx_max);
    tr_en("status.statusContextValue")
        .replace("{used}", &format_tokens(ctx_used.max(0.0) as u64))
        .replace("{max}", &format_tokens(ctx_max.max(0.0) as u64))
        .replace("{pct}", &pct.to_string())
}

pub fn perm_label(permission: Option<&str>) -> String {
    match permission {
        None | Some("") => String::new(),
        Some("yolo") => tr_en("status.permissionYolo"),
        Some("auto") => tr_en("status.permissionAuto"),
        Some(_) => tr_en("status.permissionManual"),
    }
}

pub fn perm_color(permission: Option<&str>) -> &'static str {
    match permission {
        Some("auto") => "var(--color-danger)",
        Some("yolo") => "var(--color-warning)",
        _ => "var(--color-text)",
    }
}

pub fn cost_text(cost_usd: Option<f64>) -> String {
    match cost_usd {
        Some(cost) if cost > 0.0 => format!("${cost:.4}"),
        _ => tr_en("status.statusNone"),
    }
}

pub fn set_thinking_segment(current: &mut String, segment: &str) {
    *current = segment.to_string();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_context_percentage_cost_and_permission_colors() {
        assert_eq!(context_pct(0.0, 0.0), 0);
        assert_eq!(context_pct(1.0, 200.0), 1);
        assert_eq!(context_pct(250.0, 200.0), 100);
        assert_eq!(perm_color(Some("auto")), "var(--color-danger)");
        assert_eq!(perm_color(Some("yolo")), "var(--color-warning)");
        assert_eq!(perm_color(Some("manual")), "var(--color-text)");
        assert_eq!(cost_text(Some(0.12345)), "$0.1235");
        assert_eq!(cost_text(Some(0.0)), tr_en("status.statusNone"));
        assert_eq!(commit_segment("on", "high"), "high");
    }
}
