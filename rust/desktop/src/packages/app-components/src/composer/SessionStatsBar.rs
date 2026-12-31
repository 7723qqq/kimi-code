//! Session statistics bar (renderer/composer/SessionStatsBar.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::formatTokens::format_tokens;
use crate::packages::app_core::src::lib::session_stats::{
    computeSessionStats, firstTokenAverageMs, formatStatDuration, formatTokenSpeed,
    sessionCacheHitRate, SessionStats,
};

fn tr_value(locale: Locale, key: &str, pairs: &[(&str, String)]) -> String {
    let template = t(locale, key);
    let template = if let Some((singular, plural)) = template.split_once(" | ") {
        match pairs
            .iter()
            .find(|(name, _)| *name == "count")
            .and_then(|(_, v)| v.parse::<i64>().ok())
        {
            Some(1) => singular,
            Some(_) => plural,
            None => plural,
        }
    } else {
        template
    };
    let mut out = template.to_string();
    for (name, value) in pairs {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

pub fn speed_label(speed: Option<f64>, locale: Locale) -> Option<String> {
    let value = speed?;
    if value <= 0.0 {
        return None;
    }
    Some(tr_value(
        locale,
        "composer.statsTokenSpeed",
        &[("speed", formatTokenSpeed(value))],
    ))
}

pub fn close(open: &mut bool) {
    *open = false;
}

pub fn dismiss(open: &mut bool) -> bool {
    close(open);
    true
}

pub fn session_stats_has_readout(stats: &SessionStats) -> bool {
    stats.turnCount > 0
        || stats.stepCount > 0
        || stats.llmTotalMs > 0.0
        || stats.toolTotalMs > 0.0
        || stats.tokenSpeedStep.is_some()
        || stats.tokenSpeedAverage.is_some()
        || sessionCacheHitRate(stats).is_some()
        || stats.inputTokens > 0.0
        || stats.outputTokens > 0.0
}

pub fn session_stats_groups(
    stats: &SessionStats,
    ctx_used: u64,
    ctx_max: u64,
    locale: Locale,
) -> Vec<Vec<String>> {
    let mut result: Vec<Vec<String>> = Vec::new();
    if stats.turnCount > 0 || stats.stepCount > 0 {
        result.push(vec![
            tr_value(
                locale,
                "composer.statsTurns",
                &[("count", stats.turnCount.to_string())],
            ),
            tr_value(
                locale,
                "composer.statsSteps",
                &[("count", stats.stepCount.to_string())],
            ),
        ]);
    }
    let mut timing: Vec<String> = Vec::new();
    if stats.llmTotalMs > 0.0 {
        timing.push(tr_value(
            locale,
            "composer.statsLlmTime",
            &[("time", formatStatDuration(stats.llmTotalMs))],
        ));
    }
    if stats.toolTotalMs > 0.0 {
        timing.push(tr_value(
            locale,
            "composer.statsToolTime",
            &[("time", formatStatDuration(stats.toolTotalMs))],
        ));
    }
    if !timing.is_empty() {
        result.push(timing);
    }
    let mut latency: Vec<String> = Vec::new();
    if let Some(first) = firstTokenAverageMs(stats) {
        latency.push(tr_value(
            locale,
            "composer.statsFirstTokenAvg",
            &[("time", formatStatDuration(first))],
        ));
    }
    let mut speed: Vec<String> = Vec::new();
    if let Some(step) = stats.tokenSpeedStep {
        if step > 0.0 {
            speed.push(tr_value(
                locale,
                "composer.statsTokenSpeedStep",
                &[("speed", formatTokenSpeed(step))],
            ));
        }
    }
    if let Some(avg) = stats.tokenSpeedAverage {
        if avg > 0.0 {
            speed.push(tr_value(
                locale,
                "composer.statsTokenSpeedAverage",
                &[("speed", formatTokenSpeed(avg))],
            ));
        }
    }
    if !speed.is_empty() {
        latency.push(speed.join(" · "));
    }
    if !latency.is_empty() {
        result.push(latency);
    }
    if let Some(hit) = sessionCacheHitRate(stats) {
        result.push(vec![tr_value(
            locale,
            "composer.statsCache",
            &[("pct", hit.to_string())],
        )]);
    }
    if stats.inputTokens > 0.0 || stats.outputTokens > 0.0 {
        result.push(vec![tr_value(
            locale,
            "composer.statsInputOutput",
            &[
                (
                    "input",
                    format_tokens(stats.inputTokens.max(0.0).round() as u64),
                ),
                (
                    "output",
                    format_tokens(stats.outputTokens.max(0.0).round() as u64),
                ),
            ],
        )]);
    }
    if ctx_max > 0 {
        let pct = ((ctx_used as f64 / ctx_max as f64) * 100.0)
            .ceil()
            .clamp(0.0, 100.0) as i64;
        result.push(vec![tr_value(
            locale,
            "composer.statsContext",
            &[
                ("pct", pct.to_string()),
                ("tokens", format_tokens(ctx_used)),
                ("max", format_tokens(ctx_max)),
            ],
        )]);
    }
    result
}

impl Desktop {
    pub fn session_stats_bar_el(&self, th: Theme, _cx: &mut Context<Self>) -> Option<AnyElement> {
        let turns = self
            .view
            .get("turns")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if turns.is_empty() {
            return None;
        }
        let stats = computeSessionStats(turns);
        if !session_stats_has_readout(&stats) {
            return None;
        }
        let locale = self.locale();
        let groups = session_stats_groups(&stats, self.ctx_tokens, self.ctx_max, locale);
        let mut row = div()
            .id("session-stats-bar")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .mx(px(2.))
            .mb(px(6.))
            .text_size(px(11.))
            .text_color(th.muted)
            .child(
                div()
                    .w_full()
                    .text_size(px(0.))
                    .h(px(0.))
                    .child(t(locale, "composer.sessionStatsAria")),
            );
        for (gi, group) in groups.iter().enumerate() {
            if gi > 0 {
                row = row.child(
                    div()
                        .flex_none()
                        .text_color(th.faint)
                        .child("|"),
                );
            }
            let mut group_el = div().flex().flex_row().items_center().gap_x(px(4.));
            for (ii, item) in group.iter().enumerate() {
                if ii > 0 {
                    group_el = group_el.child(
                        div()
                            .flex_none()
                            .text_color(th.faint)
                            .child("·"),
                    );
                }
                group_el = group_el.child(div().flex_none().child(item.clone()));
            }
            row = row.child(group_el);
        }
        Some(row.into_any_element())
    }
}

#[cfg(test)]
mod tests {
        use super::{session_stats_groups, session_stats_has_readout, Locale};
    use crate::packages::app_core::src::lib::session_stats::emptySessionStats;

    #[core::prelude::v1::test]
    fn empty_stats_have_no_readout_and_groups_format() {
        let mut stats = emptySessionStats();
        assert!(!session_stats_has_readout(&stats));
        stats.turnCount = 2;
        stats.stepCount = 1;
        stats.llmTotalMs = 1500.0;
        stats.toolTotalMs = 500.0;
        stats.firstTokenTotalMs = 800.0;
        stats.firstTokenSampleCount = 2;
        stats.inputTokens = 1200.0;
        stats.outputTokens = 300.0;
        stats.cacheReadTokens = 800.0;
        stats.cacheMissTokens = 200.0;
        stats.cacheOtherTokens = 0.0;
        stats.tokenSpeedAverage = Some(42.5);
        assert!(session_stats_has_readout(&stats));
        let locale = t_locale();
        let groups = session_stats_groups(&stats, 500, 1000, locale);
        assert!(groups.len() >= 5);
        let flat: Vec<String> = groups.into_iter().flatten().collect();
        assert!(flat.iter().any(|s| s.to_lowercase().contains("cache")));
        assert!(flat.iter().any(|s| s.contains("80%")));
    }

    fn t_locale() -> Locale {
        Locale::En
    }
}