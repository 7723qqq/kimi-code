//! Port of `packages/app-components/src/composer/ContextComposition.vue` (463 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::formatTokens::{
    formatTokenEstimate, formatTokenShare, formatTokens,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ContextComposition.vue";
pub const TS_LINES: usize = 463;

pub const TS_FUNCTIONS: &[&str] = &[
    "resolveContextUsageParts",
    "resolveContextWindowCapacity",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ContextUsageParts", "interface"),
    ("ContextWindowCapacity", "interface"),
    ("resolveContextUsageParts", "function"),
    ("resolveContextWindowCapacity", "function"),
];

pub const DEFAULT_COMPACTION_TRIGGER_RATIO: f64 = 0.85;
pub const DEFAULT_RESERVED_CONTEXT_SIZE: f64 = 50_000.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextUsageParts {
    pub used: String,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextWindowCapacity {
    pub used: f64,
    pub max: f64,
    pub free_space: f64,
    pub auto_compact_buffer: f64,
}

pub fn context_composition_el(cap: &ContextWindowCapacity, th: Theme) -> Div {
    let pct = if cap.max > 0.0 {
        ((cap.used / cap.max) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(11.))
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .child(div().text_color(th.muted).child(format!("{pct:.0}%")))
                .child(div().text_color(th.faint).child(format!("{} / {}", formatTokens(cap.used as i64), formatTokens(cap.max as i64)))),
        )
        .child(
            div()
                .h(px(4.))
                .w_full()
                .rounded_full()
                .bg(th.hover)
                .child(div().h_full().rounded_full().bg(if pct >= 85.0 { th.warning } else { th.accent })),
        )
}

pub fn resolve_context_window_capacity(
    snapshot_used: Option<f64>,
    snapshot_max: Option<f64>,
    group_sum: f64,
    ctx_used: Option<f64>,
    ctx_max: Option<f64>,
    loop_control: Option<&Value>,
) -> Option<ContextWindowCapacity> {
    let max = snapshot_max.or(ctx_max).unwrap_or(0.0);
    if max <= 0.0 {
        return None;
    }
    let used = snapshot_used.or(ctx_used).unwrap_or(group_sum).max(0.0);
    let lc = loop_control.and_then(Value::as_object);
    let raw_ratio = lc
        .and_then(|o| o.get("compaction_trigger_ratio").or_else(|| o.get("compactionTriggerRatio")))
        .and_then(Value::as_f64);
    let trigger_ratio = match raw_ratio {
        Some(r) if r.is_finite() && (0.5..=0.99).contains(&r) => r,
        _ => DEFAULT_COMPACTION_TRIGGER_RATIO,
    };
    let raw_reserved = lc
        .and_then(|o| o.get("reserved_context_size").or_else(|| o.get("reservedContextSize")))
        .and_then(Value::as_f64);
    let reserved_size = match raw_reserved {
        Some(r) if r.is_finite() && r >= 0.0 => r.floor(),
        _ => DEFAULT_RESERVED_CONTEXT_SIZE,
    };
    let ratio_threshold = (max * trigger_ratio).ceil();
    let reserved_threshold = if reserved_size > 0.0 && reserved_size < max {
        max - reserved_size
    } else {
        max
    };
    let auto_compact_threshold = ratio_threshold.min(reserved_threshold);
    let auto_compact_buffer = (max - auto_compact_threshold).max(0.0);
    let free_space = (auto_compact_threshold - used).max(0.0);
    Some(ContextWindowCapacity { used, max, free_space, auto_compact_buffer })
}

pub fn resolve_context_usage_parts(
    has_snapshot: bool,
    snapshot_used: Option<f64>,
    snapshot_max: Option<f64>,
    group_sum: f64,
    ctx_used: Option<f64>,
    ctx_max: Option<f64>,
    loop_control: Option<&Value>,
) -> Option<ContextUsageParts> {
    let used_tokens = snapshot_used.or(ctx_used).unwrap_or(0.0);
    let cap = resolve_context_window_capacity(
        snapshot_used,
        snapshot_max,
        group_sum,
        ctx_used,
        ctx_max,
        loop_control,
    );
    if cap.is_none() && used_tokens <= 0.0 && !has_snapshot {
        return None;
    }
    let Some(cap) = cap else {
        return Some(ContextUsageParts {
            used: formatTokens(used_tokens.max(0.0) as i64),
            detail: None,
        });
    };
    let share = ((used_tokens / cap.max) * 100.0).ceil().clamp(0.0, 100.0) as u32;
    Some(ContextUsageParts {
        used: format!("{share}%"),
        detail: Some(formatTokens(cap.max as i64)),
    })
}

pub fn format_group_tokens_and_share(tokens: i64, max_tokens: i64) -> (String, String) {
    let estimate = formatTokenEstimate(tokens);
    let share = if max_tokens > 0 {
        formatTokenShare(tokens, max_tokens)
    } else {
        String::new()
    };
    (estimate, share)
}

use crate::packages::app_core::src::api::types::SessionContextGroup;
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextCompositionProps {
    pub snapshot: Option<crate::packages::app_core::src::api::types::SessionContextSummary>,
    pub ctx_used: Option<f64>,
    pub ctx_max: Option<f64>,
    pub loop_control: Option<Value>,
    pub size: String,
    pub selected_roles: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextCompositionRow {
    pub role: String,
    pub name: String,
    pub count: String,
    pub tokens: String,
    pub share: String,
    pub width: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextCapacityLegend {
    pub key: String,
    pub name: String,
    pub hint: String,
    pub tokens: String,
    pub share: String,
    pub bar_label: String,
    pub visible: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextCapacityInfo {
    pub bar_free_tokens: f64,
    pub bar_buffer_tokens: f64,
    pub bar_buffer_width: Option<String>,
    pub free: ContextCapacityLegend,
    pub buffer: ContextCapacityLegend,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextCompositionEvent {
    Toggle(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextCompositionState {
    pub props: ContextCompositionProps,
    pub locale: Locale,
    pub events: Vec<ContextCompositionEvent>,
}

impl Default for ContextCompositionState {
    fn default() -> Self {
        Self {
            props: ContextCompositionProps { size: "compact".into(), ..Default::default() },
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl ContextCompositionState {
    pub fn new(props: ContextCompositionProps, locale: Locale) -> Self {
        let mut props = props;
        if props.size.is_empty() {
            props.size = "compact".into();
        }
        Self { props, locale, events: Vec::new() }
    }

    fn snapshot_tokens(&self) -> (Option<f64>, Option<f64>) {
        let Some(snapshot) = self.props.snapshot.as_ref() else {
            return (None, None);
        };
        let used = snapshot
            .tokens
            .get("used")
            .and_then(Value::as_f64)
            .or((snapshot.used > 0.0 || snapshot.tokens.is_null()).then_some(snapshot.used));
        let max = snapshot
            .tokens
            .get("max")
            .and_then(Value::as_f64)
            .or((snapshot.max > 0.0 || snapshot.tokens.is_null()).then_some(snapshot.max));
        (used, max)
    }

    fn group_sum(&self) -> f64 {
        self.props
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.groups.iter().map(|group| group.tokens.max(0.0)).sum())
            .unwrap_or(0.0)
    }

    pub fn selectable(&self) -> bool {
        self.props.selected_roles.is_some()
    }

    pub fn filtering(&self) -> bool {
        self.props
            .selected_roles
            .as_ref()
            .is_some_and(|roles| !roles.is_empty())
    }

    pub fn max_tokens(&self) -> f64 {
        let (_, snapshot_max) = self.snapshot_tokens();
        snapshot_max.or(self.props.ctx_max).unwrap_or(0.0)
    }

    pub fn group_count_label(&self, group: &SessionContextGroup) -> String {
        let key = format!("inspector.compositionCount.{}", group.role);
        let translated = t(self.locale, &key);
        let known = !translated.is_empty() && translated != key;
        let template = if known {
            translated
        } else {
            t(self.locale, "inspector.compositionCount.unknown")
        };
        let count = if group.count.fract() == 0.0 {
            format!("{}", group.count as i64)
        } else {
            group.count.to_string()
        };
        let with_commas = {
            let digits: String = count
                .chars()
                .rev()
                .enumerate()
                .map(|(i, c)| {
                    if i > 0 && i % 3 == 0 && c.is_ascii_digit() {
                        format!("{c},")
                    } else {
                        c.to_string()
                    }
                })
                .collect();
            digits.chars().rev().collect::<String>()
        };
        template.replace("{n}", &with_commas)
    }

    pub fn rows(&self) -> Vec<ContextCompositionRow> {
        let Some(snapshot) = self.props.snapshot.as_ref() else {
            return Vec::new();
        };
        let groups: Vec<&SessionContextGroup> = snapshot
            .groups
            .iter()
            .filter(|group| group.tokens > 0.0)
            .collect();
        let max_tokens = self.max_tokens();
        let scale = if max_tokens > 0.0 {
            max_tokens
        } else {
            groups.iter().map(|group| group.tokens).sum::<f64>()
        };
        groups
            .into_iter()
            .map(|group| {
                let name = {
                    let key = format!("inspector.role.{}", group.role);
                    let translated = t(self.locale, &key);
                    if !translated.is_empty() && translated != key {
                        translated.to_string()
                    } else {
                        group.role.clone()
                    }
                };
                let tokens = formatTokenEstimate(group.tokens as i64);
                let share = if max_tokens > 0.0 {
                    formatTokenShare(group.tokens as i64, max_tokens as i64)
                } else {
                    String::new()
                };
                let width = if scale > 0.0 {
                    format!("{}%", (group.tokens / scale) * 100.0)
                } else {
                    "0%".to_string()
                };
                let selected = self
                    .props
                    .selected_roles
                    .as_ref()
                    .is_some_and(|roles| roles.iter().any(|role| role == &group.role));
                ContextCompositionRow {
                    role: group.role.clone(),
                    name: name.clone(),
                    count: self.group_count_label(group),
                    tokens: tokens.clone(),
                    share,
                    width,
                    label: format!("{name} · {tokens}"),
                    selected,
                }
            })
            .collect()
    }

    pub fn capacity_info(&self) -> Option<ContextCapacityInfo> {
        let (snapshot_used, snapshot_max) = self.snapshot_tokens();
        let cap = resolve_context_window_capacity(
            snapshot_used,
            snapshot_max,
            self.group_sum(),
            self.props.ctx_used,
            self.props.ctx_max,
            self.props.loop_control.as_ref(),
        )?;
        let group_sum = self.group_sum();
        let unallocated = (cap.max - cap.used.max(group_sum)).max(0.0);
        let bar_buffer_tokens = cap.auto_compact_buffer.min(unallocated);
        let bar_free_tokens = (unallocated - bar_buffer_tokens).max(0.0);
        let free_tokens_label = if cap.free_space > 0.0 {
            formatTokenEstimate(cap.free_space as i64)
        } else {
            "0".to_string()
        };
        let free_share_label = formatTokenShare(cap.free_space as i64, cap.max as i64);
        let free_name = t(self.locale, "inspector.freeSpace").to_string();
        let compaction = crate::packages::app_components::src::settings::compaction::compaction_settings(
            self.props.loop_control.as_ref(),
        );
        let free_hint = if compaction.mode
            == crate::packages::app_components::src::settings::compaction::CompactionTriggerMode::Turns
        {
            t(self.locale, "inspector.freeSpaceTurnsHint")
                .replace("{n}", &compaction.turns.to_string())
        } else {
            t(self.locale, "inspector.freeSpaceHint").to_string()
        };
        let buffer_tokens_label = if cap.auto_compact_buffer > 0.0 {
            formatTokenEstimate(cap.auto_compact_buffer as i64)
        } else {
            "0".to_string()
        };
        let buffer_share_label = formatTokenShare(cap.auto_compact_buffer as i64, cap.max as i64);
        let buffer_name = t(self.locale, "inspector.autoCompactBuffer").to_string();
        let bar_buffer_width = if bar_free_tokens > 0.0 {
            Some(format!("{}%", (bar_buffer_tokens / cap.max) * 100.0))
        } else {
            None
        };
        Some(ContextCapacityInfo {
            bar_free_tokens,
            bar_buffer_tokens,
            bar_buffer_width,
            free: ContextCapacityLegend {
                key: "free".into(),
                name: free_name.clone(),
                hint: free_hint,
                tokens: free_tokens_label.clone(),
                share: free_share_label,
                bar_label: format!("{free_name} · {free_tokens_label}"),
                visible: None,
            },
            buffer: ContextCapacityLegend {
                key: "buffer".into(),
                name: buffer_name.clone(),
                hint: t(self.locale, "inspector.autoCompactBufferHint").to_string(),
                tokens: buffer_tokens_label.clone(),
                share: buffer_share_label,
                bar_label: format!("{buffer_name} · {buffer_tokens_label}"),
                visible: Some(cap.auto_compact_buffer > 0.0),
            },
        })
    }

    pub fn toggle_role(&mut self, role: &str) {
        self.events.push(ContextCompositionEvent::Toggle(role.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_context_capacity_buffer_and_usage_parts() {
        let cap = resolve_context_window_capacity(
            Some(50_000.0),
            Some(200_000.0),
            0.0,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(cap.auto_compact_buffer, 50_000.0);
        assert_eq!(cap.free_space, 100_000.0);

        let lc = json!({"compaction_trigger_ratio": 0.9, "reserved_context_size": 10_000});
        let custom =
            resolve_context_window_capacity(Some(100_000.0), Some(200_000.0), 0.0, None, None, Some(&lc))
                .unwrap();
        assert_eq!(custom.auto_compact_buffer, 20_000.0);
        assert_eq!(custom.free_space, 80_000.0);

        assert!(resolve_context_usage_parts(false, None, None, 0.0, None, None, None).is_none());
        let parts =
            resolve_context_usage_parts(true, Some(50_000.0), Some(200_000.0), 0.0, None, None, None)
                .unwrap();
        assert_eq!(parts.used, "25%");
        assert!(parts.detail.is_some());

        let mut turns_props = ContextCompositionProps {
            snapshot: Some(crate::packages::app_core::src::api::types::SessionContextSummary {
                used: 50_000.0,
                max: 200_000.0,
                tokens: json!({ "used": 50_000, "max": 200_000 }),
                groups: vec![],
                ..Default::default()
            }),
            loop_control: Some(json!({
                "compaction_trigger_mode": "turns",
                "compaction_trigger_turns": 12
            })),
            ..Default::default()
        };
        let turns_state = ContextCompositionState::new(turns_props.clone(), Locale::En);
        let turns_cap = turns_state.capacity_info().unwrap();
        assert_eq!(
            turns_cap.free.hint,
            "Remaining context space. Auto-compaction runs every 12 model replies."
        );
        turns_props.loop_control = Some(json!({ "compaction_trigger_mode": "tokens" }));
        let tokens_state = ContextCompositionState::new(turns_props, Locale::Zh);
        assert_eq!(
            tokens_state.capacity_info().unwrap().free.hint,
            t(Locale::Zh, "inspector.freeSpaceHint")
        );
    }
}
