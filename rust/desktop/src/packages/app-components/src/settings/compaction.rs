//! Port of `packages/app-components/src/settings/compaction.ts`.
#![allow(dead_code, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/compaction.ts";
pub const TS_LINES: usize = 19;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompactionTriggerMode {
    Tokens,
    Turns,
}

impl CompactionTriggerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tokens => "tokens",
            Self::Turns => "turns",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompactionSettings {
    pub mode: CompactionTriggerMode,
    pub turns: i64,
    pub ratio: f64,
    pub reserved: i64,
}

pub fn compaction_settings(loop_control: Option<&Value>) -> CompactionSettings {
    let config = loop_control.and_then(Value::as_object);
    let get = |snake: &str, camel: &str| {
        config.and_then(|m| m.get(snake).or_else(|| m.get(camel)))
    };
    let mode = match get("compaction_trigger_mode", "compactionTriggerMode").and_then(Value::as_str) {
        Some("turns") => CompactionTriggerMode::Turns,
        _ => CompactionTriggerMode::Tokens,
    };
    let turns = match get("compaction_trigger_turns", "compactionTriggerTurns").and_then(Value::as_f64) {
        Some(v) if v.is_finite() && v.fract() == 0.0 && v >= 1.0 && v <= 9_007_199_254_740_991.0 => v as i64,
        _ => 80,
    };
    let ratio = match get("compaction_trigger_ratio", "compactionTriggerRatio").and_then(Value::as_f64) {
        Some(v) if (0.5..=0.99).contains(&v) => v,
        _ => 0.85,
    };
    let reserved = match get("reserved_context_size", "reservedContextSize").and_then(Value::as_f64) {
        Some(v) if v.is_finite() && v >= 0.0 => v.floor() as i64,
        _ => 50_000,
    };
    CompactionSettings {
        mode,
        turns,
        ratio,
        reserved,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn resolves_defaults_and_camel_or_snake_overrides() {
        let defaults = compaction_settings(None);
        assert_eq!(defaults.mode, CompactionTriggerMode::Tokens);
        assert_eq!(defaults.turns, 80);
        assert_eq!(defaults.ratio, 0.85);
        assert_eq!(defaults.reserved, 50_000);

        let snake = json!({
            "compaction_trigger_mode": "turns",
            "compaction_trigger_turns": 42,
            "compaction_trigger_ratio": 0.72,
            "reserved_context_size": 12345.9
        });
        let s = compaction_settings(Some(&snake));
        assert_eq!(s.mode, CompactionTriggerMode::Turns);
        assert_eq!(s.turns, 42);
        assert_eq!(s.ratio, 0.72);
        assert_eq!(s.reserved, 12345);

        let camel = json!({
            "compactionTriggerMode": "turns",
            "compactionTriggerTurns": 0,
            "compactionTriggerRatio": 1.2,
            "reservedContextSize": -1
        });
        let c = compaction_settings(Some(&camel));
        assert_eq!(c.mode, CompactionTriggerMode::Turns);
        assert_eq!(c.turns, 80);
        assert_eq!(c.ratio, 0.85);
        assert_eq!(c.reserved, 50_000);
    }
}
