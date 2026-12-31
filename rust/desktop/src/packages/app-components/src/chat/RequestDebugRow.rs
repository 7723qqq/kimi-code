//! Port of `packages/app-components/src/chat/RequestDebugRow.vue` (54 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::formatTokens::format_tokens;
use crate::packages::app_core::src::lib::step_timing::{
    format_step_ms, request_cache_hit_rate, request_input_total, request_tps,
    ConversationRequestDebug as StepDebug, ConversationUsage,
};
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/RequestDebugRow.vue";
pub const TS_LINES: usize = 54;

pub const TS_FUNCTIONS: &[&str] = &["summary", "detail"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn request_debug_row_el(debug: &Value, th: Theme) -> Div {
    let text = summary(debug);
    div()
        .rounded(px(6.))
        .bg(th.sunken)
        .px(px(8.))
        .py(px(3.))
        .text_size(px(11.))
        .text_color(th.faint)
        .child(text)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub debug: Value,
}

pub fn summary(debug: &Value) -> String {
    let timing = debug.get("timing").and_then(Value::as_object);
    let usage = debug.get("usage").and_then(Value::as_object);
    let finish_reason = debug.get("finish_reason").and_then(Value::as_str);

    let stream_ms = timing.and_then(|t| t.get("stream_ms")).and_then(Value::as_f64);
    let output_tokens = usage.and_then(|u| u.get("output")).and_then(Value::as_f64);
    let tps = request_tps(StepDebug { stream_ms, output: output_tokens });

    let mut parts = Vec::new();
    if let Some(ttft) = timing.and_then(|t| t.get("first_token_ms")).and_then(Value::as_f64) {
        parts.push(format!("TTFT {}", format_step_ms(ttft)));
    }
    if let Some(speed) = tps {
        parts.push(
            tr_en("conversation.requestDebugSpeed")
                .replace("{speed}", &format!("{speed:.1}")),
        );
    }
    if let Some(u) = usage {
        let cu = ConversationUsage {
            input_other: u.get("input_other").and_then(Value::as_f64).unwrap_or(0.0),
            input_cache_read: u.get("input_cache_read").and_then(Value::as_f64).unwrap_or(0.0),
            input_cache_creation: u
                .get("input_cache_creation")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            output: u.get("output").and_then(Value::as_f64).unwrap_or(0.0),
        };
        let input_total = request_input_total(cu).max(0.0) as u64;
        parts.push(
            tr_en("conversation.requestDebugInput")
                .replace("{tokens}", &format_tokens(input_total)),
        );
        if let Some(pct) = request_cache_hit_rate(cu) {
            parts.push(
                tr_en("conversation.requestDebugCache")
                    .replace("{pct}", &format!("{}", pct as i64)),
            );
        }
        parts.push(
            tr_en("conversation.requestDebugOutput")
                .replace("{tokens}", &format_tokens(cu.output.max(0.0) as u64)),
        );
    }
    if let Some(reason) = finish_reason.filter(|s| !s.is_empty()) {
        parts.push(reason.to_string());
    }
    parts.join(" · ")
}

pub fn detail(debug: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(timing) = debug.get("timing").and_then(Value::as_object) {
        for (name, ms) in timing {
            lines.push(format!("{name} {ms}"));
        }
    }
    if let Some(usage) = debug.get("usage").and_then(Value::as_object) {
        for (name, tokens) in usage {
            lines.push(format!("{name} {tokens}"));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_request_debug_summary_and_detail() {
        let debug = json!({
            "timing": { "first_token_ms": 250.0, "stream_ms": 1000.0 },
            "usage": { "input_other": 20.0, "input_cache_read": 80.0, "input_cache_creation": 0.0, "output": 50.0 },
            "finish_reason": "stop"
        });
        let s = summary(&debug);
        assert!(s.contains("TTFT 250ms"));
        assert!(s.contains("stop"));
        let d = detail(&debug);
        assert!(d.contains("first_token_ms"));
        assert!(d.contains("output"));
    }
}
