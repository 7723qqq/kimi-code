//! Port of packages/app-core/src/lib/stepTiming.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::formatTokens::toFixed;

const MIN_STREAM_MS_FOR_TPS: f64 = 50.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConversationUsage {
    pub input_other: f64,
    pub input_cache_read: f64,
    pub input_cache_creation: f64,
    pub output: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConversationRequestDebug {
    pub stream_ms: Option<f64>,
    pub output: Option<f64>,
}

pub fn request_input_total(usage: ConversationUsage) -> f64 {
    usage.input_other + usage.input_cache_read + usage.input_cache_creation
}

pub fn request_cache_hit_rate(usage: ConversationUsage) -> Option<f64> {
    let total = request_input_total(usage);
    if total <= 0.0 {
        None
    } else {
        Some(((usage.input_cache_read / total) * 100.0).round())
    }
}

pub fn request_tps(debug: ConversationRequestDebug) -> Option<f64> {
    let stream_ms = debug.stream_ms?;
    let output = debug.output?;
    if stream_ms < MIN_STREAM_MS_FOR_TPS || output <= 0.0 {
        None
    } else {
        Some(output / (stream_ms / 1000.0))
    }
}

pub fn format_step_ms(ms: f64) -> String {
    if ms < 1000.0 {
        format!("{}ms", ms.round())
    } else {
        format!("{}s", toFixed(ms / 1000.0, 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_usage_metrics() {
        let usage = ConversationUsage {
            input_other: 20.0,
            input_cache_read: 60.0,
            input_cache_creation: 20.0,
            output: 100.0,
        };
        assert_eq!(request_input_total(usage), 100.0);
        assert_eq!(request_cache_hit_rate(usage), Some(60.0));
        assert_eq!(request_cache_hit_rate(ConversationUsage::default()), None);
        assert_eq!(request_tps(ConversationRequestDebug { stream_ms: Some(1000.0), output: Some(50.0) }), Some(50.0));
        assert_eq!(request_tps(ConversationRequestDebug { stream_ms: Some(20.0), output: Some(50.0) }), None);
        assert_eq!(request_tps(ConversationRequestDebug { stream_ms: Some(1000.0), output: Some(0.0) }), None);
        assert_eq!(format_step_ms(420.0), "420ms");
        assert_eq!(format_step_ms(1250.0), "1.3s");
    }
}