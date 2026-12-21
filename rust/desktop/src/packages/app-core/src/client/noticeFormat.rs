//! Ported from packages/app-core/src/client/noticeFormat.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Value};

pub fn formatDetailValue(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

pub fn formatProviderErrorMessage(message: &str) -> String {
    match serde_json::from_str::<Value>(message.trim()) {
        Ok(parsed) => serde_json::to_string(&parsed).unwrap_or_else(|_| message.to_string()),
        Err(_) => message.to_string(),
    }
}

pub fn errorInfo(err: &Value) -> (Option<String>, Option<String>) {
    let name = err.get("name").and_then(Value::as_str).map(str::to_string);
    let message = err.get("message").and_then(Value::as_str).map(str::to_string);
    (name, message)
}

pub fn errorStack(err: &Value) -> Option<String> {
    let stack = err.get("stack").and_then(Value::as_str)?;
    if stack.is_empty() {
        None
    } else {
        Some(stack.to_string())
    }
}

fn pad(n: i64, width: usize) -> String {
    format!("{:0width$}", n, width = width)
}

pub fn formatTimestamp(ms: Option<f64>) -> Option<String> {
    let ms = ms?;
    if !ms.is_finite() {
        return None;
    }
    let total = ms.trunc() as i64;
    let millis = total.rem_euclid(1000);
    let secs = total.div_euclid(1000);
    let (y, m, d, hh, mm) = crate::packages::app_core::src::lib::format_zoned_date_time::utc_civil(secs);
    let ss = secs.rem_euclid(60);
    if !(0..=9999).contains(&y) {
        return None;
    }
    Some(format!(
        "{}-{}-{}T{}:{}:{}.{}Z",
        pad(y, 4),
        pad(m as i64, 2),
        pad(d as i64, 2),
        pad(hh as i64, 2),
        pad(mm as i64, 2),
        pad(ss, 2),
        pad(millis, 3)
    ))
}

pub fn formatDuration(ms: Option<f64>) -> Option<String> {
    let ms = ms?;
    if !ms.is_finite() {
        return None;
    }
    let rounded = ms.round();
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    Some(format!("{}ms", rounded as i64))
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use super::*;

    #[core::prelude::v1::test]
    fn formats_values_and_messages() {
        assert_eq!(formatDetailValue(&json!("ok")), "ok");
        assert_eq!(formatDetailValue(&json!({"a": 1})), "{\"a\":1}");
        assert_eq!(formatProviderErrorMessage(" {\"error\": \"bad\"} "), "{\"error\":\"bad\"}");
        assert_eq!(formatProviderErrorMessage("plain"), "plain");
        assert_eq!(errorInfo(&json!({"name":"E","message":"m"})), (Some("E".into()), Some("m".into())));
        assert_eq!(errorStack(&json!({"stack": ""})), None);
    }

    #[core::prelude::v1::test]
    fn formats_timestamps_and_durations() {
        assert_eq!(formatTimestamp(Some(0.0)).as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(formatTimestamp(Some(1_704_164_645_678.0)).as_deref(), Some("2024-01-02T03:04:05.678Z"));
        assert_eq!(formatTimestamp(Some(f64::NAN)), None);
        assert_eq!(formatDuration(Some(12.4)).as_deref(), Some("12ms"));
        assert_eq!(formatDuration(Some(12.6)).as_deref(), Some("13ms"));
    }
}