//! Ported from apps/desktop/src/main/diagnostics/renderer-log.ts (162 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MAX_MESSAGE_CHARS: usize = 2_000;
pub const MAX_DETAIL_JSON_CHARS: usize = 4_096;
pub const RATE_LIMIT_WINDOW_MS: i64 = 60_000;
pub const RATE_LIMIT_MAX_LINES: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererLogLevel {
    Info,
    Warn,
    Error,
}

impl RendererLogLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RendererLogPayload {
    pub level: RendererLogLevel,
    pub message: String,
    pub detail: Option<Value>,
}

/// renderer-log.ts: asRendererLogPayload
pub fn as_renderer_log_payload(value: &Value) -> Option<RendererLogPayload> {
    let obj = value.as_object()?;
    let level = RendererLogLevel::parse(obj.get("level")?.as_str()?)?;
    let message = obj.get("message")?.as_str()?;
    if message.is_empty() {
        return None;
    }
    Some(RendererLogPayload {
        level,
        message: message.to_string(),
        detail: obj.get("detail").cloned(),
    })
}

fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("token")
        || key.contains("api_key")
        || key.contains("apikey")
        || key.contains("api-key")
        || key.contains("password")
        || key.contains("secret")
        || key.contains("cookie")
        || key.contains("credential")
        || key.contains("authorization")
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("api_key")
        || key.contains("api-key")
        || key.contains("apikey")
        || key.contains("authorization")
        || key.contains("token")
        || key.contains("secret")
        || key.contains("password")
        || key.contains("cookie")
        || key.contains("credential")
        || key.contains("email")
        || key.contains("phone")
        || key.contains("nickname")
        || key.contains("avatar")
}

/// renderer-log.ts: sanitizeRendererLogMessage — redacts `Bearer`/`Basic`
/// schemes and secret `key=value` pairs, flattens newlines, truncates at
/// 2000 chars.
pub fn sanitize_renderer_log_message(message: &str) -> String {
    let mut redacted = String::with_capacity(message.len());
    let chars: Vec<char> = message.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        // Bearer / Basic <token>
        let rest: String = chars[i..].iter().take(8).collect();
        let lower = rest.to_ascii_lowercase();
        let scheme_len = if lower.starts_with("bearer ") {
            Some(7)
        } else if lower.starts_with("basic ") {
            Some(6)
        } else {
            None
        };
        if let Some(prefix_len) = scheme_len {
            let scheme: String = chars[i..i + prefix_len - 1].iter().collect();
            let mut end = i + prefix_len;
            while end < chars.len() && !chars[end].is_whitespace() {
                end += 1;
            }
            redacted.push_str(&scheme);
            redacted.push_str(" [redacted]");
            i = end;
            continue;
        }
        // key=value where the key looks secret and the match is at a boundary
        let boundary = i == 0 || matches!(chars[i - 1], '?' | '#' | '&' | ' ') || chars[i - 1].is_whitespace();
        if boundary {
            let mut key_end = i;
            while key_end < chars.len() && (chars[key_end].is_alphanumeric() || chars[key_end] == '_' || chars[key_end] == '-') {
                key_end += 1;
            }
            if key_end > i && key_end < chars.len() && chars[key_end] == '=' {
                let key: String = chars[i..key_end].iter().collect();
                if is_secret_key(&key) {
                    let mut end = key_end + 1;
                    while end < chars.len() && !matches!(chars[end], ' ' | '&' | '#' | '\t' | '\n' | '\r') {
                        end += 1;
                    }
                    redacted.push_str(&key);
                    redacted.push('=');
                    redacted.push_str("[redacted]");
                    i = end;
                    continue;
                }
            }
        }
        redacted.push(chars[i]);
        i += 1;
    }
    let flattened = redacted.replace('\r', "\\r").replace('\n', "\\n");
    if flattened.chars().count() > MAX_MESSAGE_CHARS {
        let kept: String = flattened.chars().take(MAX_MESSAGE_CHARS).collect();
        format!("{kept}… [+{} chars]", flattened.chars().count() - MAX_MESSAGE_CHARS)
    } else {
        flattened
    }
}

fn is_base64ish(value: &str) -> bool {
    value.chars().count() >= 200
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
}

fn sanitize_detail_value(value: &Value, depth: usize) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => {
            if is_base64ish(text) {
                json!(format!("[base64-like, {} chars omitted]", text.chars().count()))
            } else {
                json!(sanitize_renderer_log_message(text))
            }
        }
        Value::Array(items) => {
            let mut out: Vec<Value> = items.iter().take(50).map(|v| sanitize_detail_value(v, depth + 1)).collect();
            if items.len() > 50 {
                out.push(json!(format!("[+{} more items]", items.len() - 50)));
            }
            Value::Array(out)
        }
        Value::Object(map) => {
            if depth >= 6 {
                return json!("[max depth]");
            }
            let mut out = serde_json::Map::new();
            for (key, entry) in map.iter().take(50) {
                out.insert(
                    key.clone(),
                    if is_sensitive_key(key) {
                        json!("[redacted]")
                    } else {
                        sanitize_detail_value(entry, depth + 1)
                    },
                );
            }
            if map.len() > 50 {
                out.insert("_truncatedKeys".into(), json!(map.len() - 50));
            }
            Value::Object(out)
        }
    }
}

/// renderer-log.ts: serializeRendererLogDetail
pub fn serialize_renderer_log_detail(detail: Option<&Value>) -> Option<String> {
    let detail = detail?;
    let sanitized = sanitize_detail_value(detail, 0);
    let json = serde_json::to_string(&sanitized).unwrap_or_else(|_| "undefined".into());
    Some(if json.chars().count() > MAX_DETAIL_JSON_CHARS {
        let kept: String = json.chars().take(MAX_DETAIL_JSON_CHARS).collect();
        format!("{kept}… [truncated]")
    } else {
        json
    })
}

/// renderer-log.ts: createRendererLogWriter state (rate limit + dropped count).
pub struct RendererLogWriter {
    window_start: i64,
    written: usize,
    dropped: usize,
    prefix: String,
}

impl RendererLogWriter {
    pub fn new(now_ms: i64, prefix: &str) -> Self {
        Self { window_start: now_ms, written: 0, dropped: 0, prefix: prefix.to_string() }
    }

    /// Returns the line to write, or `None` when the line was dropped.
    /// `Some((level, line, dropped_flush))` — `dropped_flush` is the warning
    /// line emitted when a rate-limit window rolls over.
    pub fn write(
        &mut self,
        payload: &Value,
        now_ms: i64,
        source: Option<&str>,
    ) -> Option<(RendererLogLevel, String, Option<String>)> {
        let parsed = as_renderer_log_payload(payload)?;
        let mut dropped_flush = None;
        if now_ms - self.window_start >= RATE_LIMIT_WINDOW_MS {
            if self.dropped > 0 {
                dropped_flush = Some(format!(
                    "[{}] dropped {} log line(s) in the last minute (rate limit)",
                    self.prefix, self.dropped
                ));
                self.dropped = 0;
            }
            self.window_start = now_ms;
            self.written = 0;
        }
        if self.written >= RATE_LIMIT_MAX_LINES {
            self.dropped += 1;
            return None;
        }
        self.written += 1;
        let detail = serialize_renderer_log_detail(parsed.detail.as_ref());
        let mut line = format!("[{}] {}", self.prefix, sanitize_renderer_log_message(&parsed.message));
        if let Some(detail) = detail {
            line.push_str("  ");
            line.push_str(&detail);
        }
        if let Some(source) = source {
            let _ = source;
        }
        Some((parsed.level, line, dropped_flush))
    }
}

pub fn renderer_log_self_checks() -> Result<(), String> {
    if as_renderer_log_payload(&json!({"level":"info","message":"m"})).is_none() {
        return Err("valid payload".into());
    }
    for bad in [json!(null), json!([]), json!({}), json!({"level":"debug","message":"m"}), json!({"level":"info","message":""}), json!({"level":"info","message":1})] {
        if as_renderer_log_payload(&bad).is_some() {
            return Err(format!("should reject {bad}"));
        }
    }
    let payload = as_renderer_log_payload(&json!({"level":"error","message":"m","detail":{"a":1}}))
        .ok_or_else(|| "payload".to_string())?;
    if payload.level != RendererLogLevel::Error || payload.detail.is_none() {
        return Err("payload fields".into());
    }
    let sanitized = sanitize_renderer_log_message("Authorization: Bearer abc123 and token=xyz&b=1");
    if sanitized.contains("abc123") || sanitized.contains("xyz") || !sanitized.contains("Bearer [redacted]") || !sanitized.contains("token=[redacted]") {
        return Err(format!("sanitize: {sanitized}"));
    }
    let plain = sanitize_renderer_log_message("plain message");
    if plain != "plain message" {
        return Err(format!("plain: {plain}"));
    }
    let newline = sanitize_renderer_log_message("a\nb\rc");
    if newline != "a\\nb\\rc" {
        return Err(format!("flatten: {newline}"));
    }
    let long = "x".repeat(MAX_MESSAGE_CHARS + 10);
    let truncated = sanitize_renderer_log_message(&long);
    if !truncated.ends_with("… [+10 chars]") || truncated.chars().count() != MAX_MESSAGE_CHARS + "… [+10 chars]".chars().count() {
        return Err(format!("truncate: {}", truncated.chars().count()));
    }
    let detail = json!({"apiKey": "secret", "nested": {"password": "p", "ok": 1}, "list": [1, 2]});
    let serialized = serialize_renderer_log_detail(Some(&detail)).ok_or_else(|| "detail".to_string())?;
    if serialized.contains("secret") || serialized.contains("\"p\"") {
        return Err(format!("detail redaction: {serialized}"));
    }
    let base64 = "A".repeat(250);
    let serialized = serialize_renderer_log_detail(Some(&json!(base64))).ok_or_else(|| "detail".to_string())?;
    if !serialized.contains("base64-like, 250 chars omitted") {
        return Err(format!("base64: {serialized}"));
    }
    let mut writer = RendererLogWriter::new(0, "renderer");
    let first = writer.write(&json!({"level":"info","message":"hello"}), 1000, None);
    if first.as_ref().map(|(level, line, _)| (level.as_str(), line.as_str())) != Some(("info", "[renderer] hello")) {
        return Err(format!("writer line: {first:?}"));
    }
    for i in 0..RATE_LIMIT_MAX_LINES {
        writer.write(&json!({"level":"info","message": format!("m{i}")}), 1000 + i as i64, None);
    }
    if writer.write(&json!({"level":"info","message":"dropped"}), 2000, None).is_some() {
        return Err("rate limit".into());
    }
    let rolled = writer.write(&json!({"level":"info","message":"after"}), RATE_LIMIT_WINDOW_MS + 1, None);
    match rolled {
        Some((_, line, Some(flush))) => {
            if !flush.contains("dropped 1 log line(s)") {
                return Err(format!("flush: {flush}"));
            }
            if line != "[renderer] after" {
                return Err(format!("after line: {line}"));
            }
        }
        other => return Err(format!("rollover: {other:?}")),
    }
    Ok(())
}

pub fn create_renderer_log_writer(now_ms: i64, prefix: Option<&str>) -> RendererLogWriter {
    RendererLogWriter::new(now_ms, prefix.unwrap_or("renderer"))
}
