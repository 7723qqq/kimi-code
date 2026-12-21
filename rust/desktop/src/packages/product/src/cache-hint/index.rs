//! Port of packages/product/src/cache-hint/index.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/product/src/cache-hint/index.ts";

#[derive(Clone, Debug, PartialEq)]
pub struct CacheHintModelRule {
    pub min_tokens_to_hint: f64,
    pub cache_duration: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CacheHintConfig {
    pub version: i64,
    pub config: Vec<(String, CacheHintModelRule)>,
}

impl CacheHintConfig {
    pub fn rule_for(&self, model_id: &str) -> Option<&CacheHintModelRule> {
        self.config
            .iter()
            .find(|(k, _)| k == model_id)
            .map(|(_, v)| v)
    }
}

#[derive(Clone, Debug)]
pub struct CacheHintInput {
    pub now: f64,
    pub last_active_at: Option<f64>,
    pub total_tokens: Option<f64>,
    pub model_id: Option<String>,
    pub config: Option<CacheHintConfig>,
    pub dismissed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheHintSkipReason {
    Dismissed,
    MissingConfig,
    MissingModel,
    MissingActivity,
    MissingTokens,
    RuleMissing,
    ClockSkew,
    WithinDuration,
    BelowThreshold,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CacheHintDecision {
    Skip(CacheHintSkipReason),
    Hint { idle_seconds: f64, total_tokens: f64 },
}

pub fn evaluate_cache_hint(input: &CacheHintInput) -> CacheHintDecision {
    use CacheHintDecision::*;
    use CacheHintSkipReason::*;
    if input.dismissed {
        return Skip(Dismissed);
    }
    let config = match &input.config {
        Some(c) => c,
        None => return Skip(MissingConfig),
    };
    let model_id = match &input.model_id {
        Some(m) => m,
        None => return Skip(MissingModel),
    };
    let last_active_at = match input.last_active_at {
        Some(v) => v,
        None => return Skip(MissingActivity),
    };
    let total_tokens = match input.total_tokens {
        Some(v) => v,
        None => return Skip(MissingTokens),
    };
    let rule = match config.rule_for(model_id) {
        Some(r) => r,
        None => return Skip(RuleMissing),
    };
    let idle_ms = input.now - last_active_at;
    if idle_ms < 0.0 {
        return Skip(ClockSkew);
    }
    if idle_ms <= rule.cache_duration * 1000.0 {
        return Skip(WithinDuration);
    }
    if total_tokens < rule.min_tokens_to_hint {
        return Skip(BelowThreshold);
    }
    Hint {
        idle_seconds: (idle_ms / 1000.0).floor(),
        total_tokens,
    }
}

pub fn format_idle_duration(idle_seconds: f64) -> String {
    let minutes = ((idle_seconds / 60.0).floor()).max(1.0);
    if minutes < 60.0 {
        return format!("{}m", minutes as i64);
    }
    let hours = (minutes / 60.0).floor();
    if hours < 24.0 {
        let rest = minutes % 60.0;
        return if rest == 0.0 {
            format!("{}h", hours as i64)
        } else {
            format!("{}h {}m", hours as i64, rest as i64)
        };
    }
    let days = (hours / 24.0).floor();
    let rest_hours = hours % 24.0;
    if rest_hours == 0.0 {
        format!("{}d", days as i64)
    } else {
        format!("{}d {}h", days as i64, rest_hours as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, CacheHintModelRule, CacheHintConfig, CacheHintInput, CacheHintSkipReason, CacheHintDecision, evaluate_cache_hint, format_idle_duration};

    fn cfg() -> CacheHintConfig {
        CacheHintConfig {
            version: 1,
            config: vec![(
                "kimi-k2".into(),
                CacheHintModelRule {
                    min_tokens_to_hint: 1000.0,
                    cache_duration: 100.0,
                },
            )],
        }
    }

    #[core::prelude::v1::test]
    fn decision_order_matches_ts() {
        let mut input = CacheHintInput {
            now: 10_000.0 + 200_000.0,
            last_active_at: Some(10_000.0),
            total_tokens: Some(5000.0),
            model_id: Some("kimi-k2".into()),
            config: Some(cfg()),
            dismissed: false,
        };
        assert_eq!(
            evaluate_cache_hint(&input),
            CacheHintDecision::Hint { idle_seconds: 200.0, total_tokens: 5000.0 }
        );
        input.dismissed = true;
        assert_eq!(evaluate_cache_hint(&input), CacheHintDecision::Skip(CacheHintSkipReason::Dismissed));
        input.dismissed = false;
        input.config = None;
        assert_eq!(evaluate_cache_hint(&input), CacheHintDecision::Skip(CacheHintSkipReason::MissingConfig));
        input.config = Some(cfg());
        input.model_id = None;
        assert_eq!(evaluate_cache_hint(&input), CacheHintDecision::Skip(CacheHintSkipReason::MissingModel));
        input.model_id = Some("other".into());
        assert_eq!(evaluate_cache_hint(&input), CacheHintDecision::Skip(CacheHintSkipReason::RuleMissing));
        input.model_id = Some("kimi-k2".into());
        input.total_tokens = Some(999.0);
        assert_eq!(evaluate_cache_hint(&input), CacheHintDecision::Skip(CacheHintSkipReason::BelowThreshold));
        input.total_tokens = Some(5000.0);
        input.now = input.last_active_at.unwrap() - 1.0;
        assert_eq!(evaluate_cache_hint(&input), CacheHintDecision::Skip(CacheHintSkipReason::ClockSkew));
    }

    #[core::prelude::v1::test]
    fn idle_duration_formatting() {
        assert_eq!(format_idle_duration(1.0), "1m");
        assert_eq!(format_idle_duration(59.0), "1m");
        assert_eq!(format_idle_duration(3600.0), "1h");
        assert_eq!(format_idle_duration(3600.0 + 120.0), "1h 2m");
        assert_eq!(format_idle_duration(86_400.0), "1d");
        assert_eq!(format_idle_duration(86_400.0 + 3600.0), "1d 1h");
    }
}