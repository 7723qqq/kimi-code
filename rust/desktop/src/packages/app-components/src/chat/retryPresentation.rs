//! Port of packages/app-components/src/chat/retryPresentation.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::contracts::{translate, Translator};
use crate::packages::app_core::src::lib::format_duration::{format_duration, FormatDurationOptions, SecondsDisplay};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatTurnRetry {
    pub next_attempt: i64,
    pub max_attempts: i64,
    pub delay_ms: Option<f64>,
    pub status_code: Option<i64>,
    pub error_name: Option<String>,
    pub error_message: Option<String>,
}

pub fn retry_delay_label(retry: &ChatTurnRetry, t: &Translator<'_>) -> Option<String> {
    retry_delay_label_with_locale(retry, t, "en")
}

pub fn retry_delay_label_with_locale(retry: &ChatTurnRetry, t: &Translator<'_>, locale: &str) -> Option<String> {
    let delay = retry.delay_ms?;
    if delay <= 0.0 {
        Some(translate(t, "conversation.retrySending", &[]))
    } else {
        let duration = format_duration(
            (delay / 1000.0).ceil() * 1000.0,
            locale,
            &FormatDurationOptions {
                seconds_display: SecondsDisplay::Always,
                ..Default::default()
            },
        );
        Some(translate(
            t,
            "conversation.retryDelaySeconds",
            &[("duration", Value::String(duration))],
        ))
    }
}

fn strip_retry_prefixes(text: &str, status_code: Option<i64>) -> String {
    let mut out = text.to_string();
    loop {
        let before = out.clone();
        if out.starts_with('[') {
            if let Some(close) = out.find(']') {
                let tag = &out[1..close];
                let lower_tag = tag.to_ascii_lowercase();
                if lower_tag == "retry"
                    || lower_tag.starts_with("provider.")
                    || lower_tag.starts_with("provider_")
                {
                    out = out[close + 1..].trim_start().to_string();
                }
            }
        }
        let lower = out.to_ascii_lowercase();
        if lower.starts_with("apistatuserror") {
            out = out["apistatuserror".len()..].trim_start_matches(':').trim_start().to_string();
        }
        if let Some(code) = status_code {
            let code_text = code.to_string();
            let trimmed_lower = out.to_ascii_lowercase();
            if let Some(rest) = strip_http_status(&trimmed_lower, &out, &code_text) {
                out = rest;
            }
        }
        if out == before {
            break;
        }
    }
    out.trim().to_string()
}

fn strip_http_status(lower: &str, original: &str, code: &str) -> Option<String> {
    let start = if lower.starts_with("http") {
        let after_http = &lower[4..];
        let spaces = after_http.len() - after_http.trim_start().len();
        if spaces == 0 {
            return None;
        }
        4 + spaces
    } else if lower.starts_with(code) {
        0
    } else {
        return None;
    };
    if !lower[start..].starts_with(code) {
        return None;
    }
    let mut end = start + code.len();
    let bytes = original.as_bytes();
    while end < bytes.len() && (bytes[end] as char).is_whitespace() {
        end += 1;
    }
    if end < original.len() && matches!(original.as_bytes()[end] as char, ':' | '-' | '–' | '—') {
        end += 1;
        while end < bytes.len() && (bytes[end] as char).is_whitespace() {
            end += 1;
        }
    }
    Some(original[end..].to_string())
}

fn extract_json_message(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    if let Some(message) = value.get("error").and_then(|e| e.get("message")).and_then(Value::as_str) {
        return Some(message.to_string());
    }
    value.get("message").and_then(Value::as_str).map(str::to_string)
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clean_retry_error_message(raw: Option<&str>, status_code: Option<i64>) -> String {
    let mut text = strip_retry_prefixes(&collapse_ws(raw.unwrap_or("")), status_code);
    if text.starts_with('{') && text.ends_with('}') {
        if let Some(extracted) = extract_json_message(&text) {
            text = strip_retry_prefixes(&collapse_ws(&extracted), status_code);
        }
    }
    text
}

pub fn retry_raw_reason(retry: &ChatTurnRetry) -> String {
    let detail = clean_retry_error_message(retry.error_message.as_deref(), retry.status_code);
    if let Some(code) = retry.status_code {
        return if detail.is_empty() { code.to_string() } else { format!("{} · {}", code, detail) };
    }
    if !detail.is_empty() {
        return detail;
    }
    let name = retry.error_name.as_deref().map(str::trim).unwrap_or("");
    if name.is_empty() { "error".to_string() } else { name.to_string() }
}

pub fn retry_tooltip_text(retry: &ChatTurnRetry, t: &Translator<'_>) -> String {
    retry_tooltip_text_with_locale(retry, t, "en")
}

pub fn retry_tooltip_text_with_locale(retry: &ChatTurnRetry, t: &Translator<'_>, locale: &str) -> String {
    let name = retry.error_name.as_deref().map(str::trim).unwrap_or("");
    let name = if name.is_empty() { "error" } else { name };
    let header = match retry.status_code {
        Some(code) if code != 0 => format!("{} · HTTP {}", name, code),
        _ => name.to_string(),
    };
    let cleaned = clean_retry_error_message(retry.error_message.as_deref(), retry.status_code);
    let detail = if cleaned.is_empty() { translate(t, "conversation.retryNoDetail", &[]) } else { cleaned };
    let secs = (retry.delay_ms.unwrap_or(0.0).max(0.0) / 1000.0).ceil();
    let attempt = if retry.delay_ms.is_some() && secs > 0.0 {
        let duration = format_duration(
            secs * 1000.0,
            locale,
            &FormatDurationOptions {
                seconds_display: SecondsDisplay::Always,
                ..Default::default()
            },
        );
        translate(
            t,
            "conversation.retryAttemptDetail",
            &[
                ("n", Value::from(retry.next_attempt)),
                ("max", Value::from(retry.max_attempts)),
                ("duration", Value::String(duration)),
            ],
        )
    } else {
        translate(t, "conversation.retrySending", &[])
    };
    format!("{}\n{}\n{}", header, detail, attempt)
}

fn non_empty<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.is_empty() { fallback } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::contracts::Translator;
    use serde_json::Value;

    fn t(key: &str, params: Option<&serde_json::Map<String, Value>>) -> String {
        match params {
            None => key.to_string(),
            Some(map) => format!("{}:{:?}", key, map.get("duration").and_then(Value::as_str)),
        }
    }

    #[core::prelude::v1::test]
    fn strips_prefixes_and_extracts_json_message() {
        assert_eq!(
            clean_retry_error_message(Some("[retry] APIStatusError: HTTP 429: rate limited"), Some(429)),
            "rate limited"
        );
        assert_eq!(
            clean_retry_error_message(Some("{\"error\":{\"message\":\"[provider.x] boom\"}}"), Some(500)),
            "boom"
        );
        assert_eq!(clean_retry_error_message(None, None), "");
    }

    #[core::prelude::v1::test]
    fn builds_retry_labels_and_tooltips() {
        let retry = ChatTurnRetry {
            next_attempt: 2,
            max_attempts: 5,
            delay_ms: Some(1500.0),
            status_code: Some(429),
            error_name: Some("RateLimit".into()),
            error_message: Some("HTTP 429: slow down".into()),
        };
        let tr: Box<Translator<'_>> = Box::new(t);
        assert_eq!(retry_delay_label(&retry, tr.as_ref()).as_deref(), Some("conversation.retryDelaySeconds:Some(\"2s\")"));
        assert_eq!(retry_raw_reason(&retry), "429 · slow down");
        assert!(retry_tooltip_text(&retry, tr.as_ref()).contains("RateLimit · HTTP 429"));
    }
}