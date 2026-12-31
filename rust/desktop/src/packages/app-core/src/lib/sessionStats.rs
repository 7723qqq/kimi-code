//! Port of packages/app-core/src/lib/sessionStats.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::Value;

const MIN_SAMPLE_TOKENS: f64 = 2.0;
const MIN_STEP_WINDOW_MS: f64 = 500.0;

#[derive(Clone, Debug, PartialEq)]
pub struct SessionStats {
    pub turnCount: i64,
    pub stepCount: i64,
    pub llmTotalMs: f64,
    pub toolTotalMs: f64,
    pub firstTokenTotalMs: f64,
    pub firstTokenSampleCount: i64,
    pub inputTokens: f64,
    pub outputTokens: f64,
    pub cacheReadTokens: f64,
    pub cacheMissTokens: f64,
    pub cacheOtherTokens: f64,
    pub decodeMs: f64,
    pub decodeTokens: f64,
    pub tokenSpeedStep: Option<f64>,
    pub tokenSpeedAverage: Option<f64>,
}

pub fn emptySessionStats() -> SessionStats {
    SessionStats {
        turnCount: 0,
        stepCount: 0,
        llmTotalMs: 0.0,
        toolTotalMs: 0.0,
        firstTokenTotalMs: 0.0,
        firstTokenSampleCount: 0,
        inputTokens: 0.0,
        outputTokens: 0.0,
        cacheReadTokens: 0.0,
        cacheMissTokens: 0.0,
        cacheOtherTokens: 0.0,
        decodeMs: 0.0,
        decodeTokens: 0.0,
        tokenSpeedStep: None,
        tokenSpeedAverage: None,
    }
}

fn is_duration(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite() && *v >= 0.0)
}

fn parse_iso_ms(iso: &str) -> Option<f64> {
    let secs = super::parse_iso_secs(iso)?;
    let frac = iso
        .get(19..)
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                None
            } else {
                digits
                    .parse::<f64>()
                    .ok()
                    .map(|v| v / 10f64.powi(digits.len() as i32))
            }
        })
        .unwrap_or(0.0);
    Some(secs as f64 * 1000.0 + frac * 1000.0)
}

fn measure_step(
    first_token_at_ms: Option<f64>,
    last_token_at_ms: Option<f64>,
    output_tokens: f64,
) -> Option<(f64, f64)> {
    let first = first_token_at_ms?;
    let last = last_token_at_ms?;
    if !output_tokens.is_finite() || output_tokens < MIN_SAMPLE_TOKENS {
        return None;
    }
    let window_ms = last - first;
    if !window_ms.is_finite() || window_ms <= 0.0 {
        return None;
    }
    Some((output_tokens - 1.0, window_ms))
}

pub fn computeSessionStats(turns: &[Value]) -> SessionStats {
    let mut stats = emptySessionStats();
    let mut last_step_speed: Option<f64> = None;

    for turn in turns {
        if turn.get("kind").and_then(Value::as_str) != Some("agent") {
            continue;
        }
        stats.turnCount += 1;
        if let Some(items) = turn.get("items").and_then(Value::as_array) {
            for item in items {
                if item.get("type").and_then(Value::as_str) != Some("tool_call") {
                    continue;
                }
                let Some(ended_at) = item.get("ended_at").and_then(Value::as_str) else {
                    continue;
                };
                let Some(started_at) = item.get("started_at").and_then(Value::as_str) else {
                    continue;
                };
                let (Some(started), Some(ended)) = (parse_iso_ms(started_at), parse_iso_ms(ended_at)) else {
                    continue;
                };
                let delta = ended - started;
                if delta > 0.0 {
                    stats.toolTotalMs += delta;
                }
            }
        }
        if let Some(steps) = turn.get("steps").and_then(Value::as_array) {
            for step in steps {
                stats.stepCount += 1;
                let timing = step.get("timing").filter(|v| v.is_object());
                if let Some(timing) = timing {
                    if let Some(stream_ms) = is_duration(timing.get("stream_ms").and_then(Value::as_f64)) {
                        stats.llmTotalMs += stream_ms;
                    }
                    if let Some(first_token_ms) =
                        is_duration(timing.get("first_token_ms").and_then(Value::as_f64))
                    {
                        stats.firstTokenTotalMs += first_token_ms;
                        stats.firstTokenSampleCount += 1;
                    }
                }
                let Some(usage) = step.get("usage").filter(|v| v.is_object()) else {
                    continue;
                };
                let usage_num = |key: &str| usage.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                let input_other = usage_num("input_other");
                let input_cache_read = usage_num("input_cache_read");
                let input_cache_creation = usage_num("input_cache_creation");
                let output = usage_num("output");
                stats.inputTokens += input_other + input_cache_read + input_cache_creation;
                stats.outputTokens += output;
                stats.cacheReadTokens += input_cache_read;
                stats.cacheMissTokens += input_cache_creation;
                stats.cacheOtherTokens += input_other;
                let measurement = measure_step(
                    timing.and_then(|t| t.get("first_token_offset_ms").and_then(Value::as_f64)),
                    timing.and_then(|t| t.get("last_token_offset_ms").and_then(Value::as_f64)),
                    output,
                );
                if let Some((window_tokens, window_ms)) = measurement {
                    stats.decodeMs += window_ms;
                    stats.decodeTokens += window_tokens;
                    if window_ms >= MIN_STEP_WINDOW_MS {
                        last_step_speed = Some((window_tokens / window_ms) * 1000.0);
                    }
                }
            }
        }
    }

    stats.tokenSpeedStep = last_step_speed;
    stats.tokenSpeedAverage =
        if stats.decodeMs > 0.0 && stats.decodeTokens > 0.0 {
            Some((stats.decodeTokens / stats.decodeMs) * 1000.0)
        } else {
            None
        };
    stats
}

pub fn firstTokenAverageMs(stats: &SessionStats) -> Option<f64> {
    if stats.firstTokenSampleCount == 0 {
        None
    } else {
        Some(stats.firstTokenTotalMs / stats.firstTokenSampleCount as f64)
    }
}

pub fn cacheHitRatePercent(cacheRead: f64, cacheCreation: f64, inputOther: f64) -> i64 {
    if cacheCreation > 0.0 {
        return ((cacheRead / (cacheRead + cacheCreation)) * 100.0).round() as i64;
    }
    if cacheRead > 0.0 {
        let input_total = cacheRead + inputOther;
        return if input_total > 0.0 {
            ((cacheRead / input_total) * 100.0).round() as i64
        } else {
            0
        };
    }
    0
}

pub fn sessionCacheHitRate(stats: &SessionStats) -> Option<i64> {
    if stats.cacheReadTokens == 0.0 && stats.cacheMissTokens == 0.0 && stats.cacheOtherTokens == 0.0 {
        return None;
    }
    Some(cacheHitRatePercent(
        stats.cacheReadTokens,
        stats.cacheMissTokens,
        stats.cacheOtherTokens,
    ))
}

pub fn formatOneDecimal(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

pub fn formatStatDuration(ms: f64) -> String {
    if !ms.is_finite() || ms <= 0.0 {
        return "0s".to_string();
    }
    let total_seconds = ms / 1000.0;
    let rounded = (total_seconds * 10.0).round() / 10.0;
    if rounded < 60.0 {
        return format!("{}s", formatOneDecimal(rounded));
    }
    let mut whole_minutes = (total_seconds / 60.0).floor() as i64;
    let mut rem_seconds = (total_seconds - whole_minutes as f64 * 60.0).round() as i64;
    if rem_seconds >= 60 {
        whole_minutes += 1;
        rem_seconds -= 60;
    }
    if whole_minutes < 60 {
        return if rem_seconds > 0 {
            format!("{whole_minutes}m{rem_seconds}s")
        } else {
            format!("{whole_minutes}m")
        };
    }
    let hours = whole_minutes / 60;
    format!("{hours}h{}m", whole_minutes % 60)
}

pub fn formatTokenSpeed(speed: f64) -> String {
    if !speed.is_finite() || speed <= 0.0 {
        return "0".to_string();
    }
    if speed >= 100.0 {
        format!("{}", speed.round() as i64)
    } else {
        formatOneDecimal(speed)
    }
}

fn usage_tokens(input_other: f64, input_cache_read: f64, input_cache_creation: f64) -> f64 {
    input_other + input_cache_read + input_cache_creation
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn computes_stats_and_cache_rate() {
        let turns = vec![json!({
            "kind": "agent",
            "items": [{
                "type": "tool_call",
                "started_at": "2026-01-01T00:00:00.000Z",
                "ended_at": "2026-01-01T00:00:01.500Z"
            }],
            "steps": [{
                "usage": {"input_other": 100, "output": 50, "input_cache_read": 300, "input_cache_creation": 100},
                "timing": {"stream_ms": 2000, "first_token_ms": 400, "first_token_offset_ms": 1000, "last_token_offset_ms": 3000}
            }]
        })];
        let s = computeSessionStats(&turns);
        assert_eq!(s.turnCount, 1);
        assert_eq!(s.stepCount, 1);
        assert_eq!(s.toolTotalMs, 1500.0);
        assert_eq!(s.inputTokens, 500.0);
        assert_eq!(s.llmTotalMs, 2000.0);
        assert_eq!(s.tokenSpeedStep, Some(24.5));
        assert_eq!(sessionCacheHitRate(&s), Some(75));
        assert_eq!(formatStatDuration(61_000.0), "1m1s");
        assert_eq!(formatTokenSpeed(24.5), "24.5");
    }
}