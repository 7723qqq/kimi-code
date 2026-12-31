//! Port of `packages/app-core/src/client/taskNotification.ts` and desktop
//! `NotificationCard` helpers.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::client::types::TaskNotification;
use crate::packages::app_core::src::lib::format_duration::{
    format_duration, FormatDurationOptions, SecondsDisplay,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/client/taskNotification.ts";
pub const TS_LINES: usize = 147;

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("NotificationStatus", "type"),
    ("notificationStatus", "function"),
    ("NotificationVariant", "type"),
    ("notificationVariant", "function"),
    ("isStockNotificationTitle", "function"),
    ("StockNotificationBody", "interface"),
    ("splitNotificationWallTime", "function"),
    ("formatNotificationDuration", "function"),
    ("compactNotificationOutputPath", "function"),
    ("cleanNotificationRest", "function"),
    ("parseStockNotificationBody", "function"),
    ("stockNotificationDisplay", "function"),
];

pub type NotificationStatus = &'static str;
pub type NotificationVariant = &'static str;

const SUBAGENT_RECOVERY_PREFIX: &str = "To recover or continue this subagent, call Agent(";

pub fn notification_status(notification_type: &str) -> NotificationStatus {
    for s in ["completed", "failed", "timed_out", "killed", "lost"] {
        if notification_type.ends_with(&format!(".{s}")) {
            return s;
        }
    }
    "info"
}

pub fn notification_variant(n: &TaskNotification) -> NotificationVariant {
    let status = notification_status(&n.r#type);
    if status == "completed" {
        return "ok";
    }
    if matches!(status, "failed" | "timed_out" | "lost") {
        return "err";
    }
    if status == "killed" {
        return "warn";
    }
    if n.severity == "error" {
        return "err";
    }
    if n.severity == "warning" {
        return "warn";
    }
    "info"
}

pub fn is_stock_notification_title(title: &str) -> bool {
    notif_is_stock_title(title)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockNotificationBody {
    pub status: String,
    pub description: String,
    pub wallTimeMs: Option<u64>,
    pub reason: Option<String>,
    pub userStopped: Option<bool>,
    pub rest: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SplitWallTimeResult<'a> {
    pub wallTimeMs: Option<u64>,
    pub content: &'a str,
    pub hadWallTime: bool,
}

pub fn split_notification_wall_time(body: &str) -> SplitWallTimeResult<'_> {
    let nl = body.find('\n');
    let first = match nl {
        Some(i) => &body[..i],
        None => body,
    }
    .trim();
    let lower = first.to_lowercase();
    let Some(rest) = lower.strip_prefix("wall time:") else {
        return SplitWallTimeResult {
            wallTimeMs: None,
            content: body,
            hadWallTime: false,
        };
    };
    let num = rest
        .trim()
        .trim_end_matches("seconds")
        .trim_end_matches("second")
        .trim();
    if num.is_empty()
        || !num
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.')
        || num.bytes().filter(|&b| b == b'.').count() > 1
        || num == "."
    {
        return SplitWallTimeResult {
            wallTimeMs: None,
            content: body,
            hadWallTime: false,
        };
    }
    let Ok(secs) = num.parse::<f64>() else {
        return SplitWallTimeResult {
            wallTimeMs: None,
            content: body,
            hadWallTime: false,
        };
    };
    let ms = (secs * 1000.0).round();
    let wall_time_ms = if ms.is_finite() && ms >= 0.0 {
        Some(ms as u64)
    } else {
        None
    };
    SplitWallTimeResult {
        wallTimeMs: wall_time_ms,
        content: match nl {
            Some(i) => &body[i + 1..],
            None => "",
        },
        hadWallTime: true,
    }
}

pub fn format_notification_duration(ms: Option<f64>, locale: &str) -> String {
    let Some(ms) = ms else {
        return String::new();
    };
    if !ms.is_finite() || ms < 0.0 {
        return String::new();
    }
    if ms == 0.0 {
        return format_duration(
            0.0,
            locale,
            &FormatDurationOptions {
                seconds_display: SecondsDisplay::Always,
                ..FormatDurationOptions::default()
            },
        );
    }
    if ms < 1000.0 {
        return "<1s".to_string();
    }
    format_duration(ms, locale, &FormatDurationOptions::default())
}

pub fn compact_notification_output_path(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let norm = norm.trim_end_matches('/');
    let parts: Vec<&str> = norm.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() <= 2 {
        return norm.to_string();
    }
    parts[parts.len() - 2..].join("/")
}

pub fn clean_notification_rest(rest: Option<&str>) -> Option<String> {
    let rest = rest?;
    if rest.is_empty() {
        return None;
    }
    match rest.find(SUBAGENT_RECOVERY_PREFIX) {
        None => Some(rest.to_string()),
        Some(idx) => {
            let trimmed = rest[..idx].trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
    }
}

fn finish_stock_body(mut parsed: StockNotificationBody) -> Option<StockNotificationBody> {
    if parsed.description == "Background process" || parsed.description == "Background agent" {
        parsed.description.clear();
    }
    Some(parsed)
}

pub fn parse_stock_notification_body(body: &str) -> Option<StockNotificationBody> {
    let split = split_notification_wall_time(body);
    if split.hadWallTime && split.content.trim().is_empty() {
        return None;
    }

    let nl = split.content.find('\n');
    let first = match nl {
        Some(i) => &split.content[..i],
        None => split.content,
    }
    .trim();
    let tail = match nl {
        Some(i) => split.content[i + 1..].trim(),
        None => "",
    };
    let rest = if tail.is_empty() {
        None
    } else {
        Some(tail.to_string())
    };
    let wall_time_ms = split.wallTimeMs;

    // 1. STOCK_STATUS_RE: /^(.+?) (completed|failed|timed out|lost)\.(?: Reason: ([\s\S]+))?$/
    {
        let (head, reason) = match first.split_once(". Reason: ") {
            Some((h, r)) => (h, Some(r.to_string())),
            None => match first.strip_suffix('.') {
                Some(h) => (h, None),
                None => ("", None),
            },
        };
        if !head.is_empty() {
            for word in ["timed out", "completed", "failed", "lost"] {
                let suffix = format!(" {word}");
                if let Some(desc) = head.strip_suffix(&suffix) {
                    if !desc.is_empty() {
                        let status = if word == "timed out" {
                            "timed_out"
                        } else {
                            word
                        };
                        return finish_stock_body(StockNotificationBody {
                            status: status.to_string(),
                            description: desc.to_string(),
                            wallTimeMs: wall_time_ms,
                            reason,
                            userStopped: None,
                            rest,
                        });
                    }
                }
            }
        }
    }

    // 2. STOCK_STOPPED_RE: /^(.+?) was stopped( by user)?\.(?: Reason: ([\s\S]+))?$/
    {
        let (head, reason) = match first.split_once(". Reason: ") {
            Some((h, r)) => (h, Some(r.to_string())),
            None => match first.strip_suffix('.') {
                Some(h) => (h, None),
                None => ("", None),
            },
        };
        if !head.is_empty() {
            if let Some(desc) = head.strip_suffix(" was stopped by user") {
                if !desc.is_empty() {
                    return finish_stock_body(StockNotificationBody {
                        status: "killed".to_string(),
                        description: desc.to_string(),
                        wallTimeMs: wall_time_ms,
                        reason,
                        userStopped: Some(true),
                        rest,
                    });
                }
            } else if let Some(desc) = head.strip_suffix(" was stopped") {
                if !desc.is_empty() {
                    return finish_stock_body(StockNotificationBody {
                        status: "killed".to_string(),
                        description: desc.to_string(),
                        wallTimeMs: wall_time_ms,
                        reason,
                        userStopped: Some(false),
                        rest,
                    });
                }
            }
        }
    }

    // 3. STOCK_V1_REASON_RE: /^(.+?) (completed|failed|timed out|lost|was killed): ([\s\S]+)\.$/
    if let Some(trimmed) = first.strip_suffix('.') {
        for word in ["completed", "failed", "timed out", "lost", "was killed"] {
            let pat = format!(" {word}: ");
            if let Some(idx) = trimmed.find(&pat) {
                if idx > 0 {
                    let desc = &trimmed[..idx];
                    let reason = &trimmed[idx + pat.len()..];
                    if !reason.is_empty() {
                        let status = match word {
                            "was killed" => "killed",
                            "timed out" => "timed_out",
                            other => other,
                        };
                        return finish_stock_body(StockNotificationBody {
                            status: status.to_string(),
                            description: desc.to_string(),
                            wallTimeMs: wall_time_ms,
                            reason: Some(reason.to_string()),
                            userStopped: None,
                            rest,
                        });
                    }
                }
            }
        }
    }

    None
}

pub fn stock_notification_display(
    title: &str,
    body: &str,
    notification_type: &str,
) -> Option<StockNotificationBody> {
    if !is_stock_notification_title(title) {
        return None;
    }
    let stock = parse_stock_notification_body(body)?;
    if stock.status != notification_status(notification_type) {
        return None;
    }
    Some(stock)
}

pub fn notif_duration_text(ms: u64) -> String {
    if ms == 0 {
        "0s".to_string()
    } else if ms < 1000 {
        "<1s".to_string()
    } else {
        format_duration_ms(ms)
    }
}

pub fn split_notif_wall_time(body: &str) -> (Option<u64>, &str) {
    let split = split_notification_wall_time(body);
    if split.hadWallTime {
        (split.wallTimeMs, split.content)
    } else {
        (None, body)
    }
}

pub fn notif_is_stock_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    let rest = t
        .strip_prefix("background process ")
        .or_else(|| t.strip_prefix("background agent "));
    matches!(
        rest,
        Some("completed" | "failed" | "timed_out" | "timed out" | "killed" | "lost")
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockNotif {
    pub description: String,
    pub user_stopped: bool,
    pub wall_ms: Option<u64>,
    pub reason: Option<String>,
    pub rest: Option<String>,
}

pub fn parse_stock_notif(title: &str, body: &str, status: &str) -> Option<StockNotif> {
    if !notif_is_stock_title(title) {
        return None;
    }
    let parsed = parse_stock_notification_body(body)?;
    if parsed.status != status {
        return None;
    }
    Some(StockNotif {
        description: parsed.description,
        user_stopped: parsed.userStopped.unwrap_or(false),
        wall_ms: parsed.wallTimeMs,
        reason: parsed.reason,
        rest: parsed.rest,
    })
}

pub fn item_duration_ms(item: &Value) -> Option<u64> {
    if let Some(ms) = item.get("duration_ms").and_then(Value::as_u64) {
        return Some(ms);
    }
    let started = parse_iso_secs(item.get("started_at").and_then(Value::as_str).unwrap_or(""))?;
    let ended = parse_iso_secs(item.get("ended_at").and_then(Value::as_str).unwrap_or(""))?;
    if ended > started {
        Some(((ended - started) * 1000) as u64)
    } else {
        None
    }
}

pub fn notif_status_of(item: &Value) -> &'static str {
    let ty = item
        .get("notification_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    let from_type = notification_status(ty);
    if from_type != "info" {
        return from_type;
    }
    match item.get("status").and_then(Value::as_str).unwrap_or("") {
        "completed" => "completed",
        "failed" => "failed",
        "timed_out" | "timed out" => "timed_out",
        "killed" => "killed",
        "lost" => "lost",
        _ => "info",
    }
}

pub fn notif_status_zh(status: &str) -> &'static str {
    match status {
        "completed" => "已完成",
        "failed" => "失败",
        "timed_out" => "超时",
        "killed" => "已终止",
        "lost" => "丢失",
        _ => "通知",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn notification_status_and_variant_match_ts() {
        assert_eq!(notification_status("task.completed"), "completed");
        assert_eq!(notification_status("task.timed_out"), "timed_out");
        assert_eq!(notification_status("task.other"), "info");

        let mut n = TaskNotification {
            r#type: "task.completed".to_string(),
            severity: "info".to_string(),
            ..Default::default()
        };
        assert_eq!(notification_variant(&n), "ok");
        n.r#type = "task.failed".to_string();
        assert_eq!(notification_variant(&n), "err");
        n.r#type = "task.killed".to_string();
        assert_eq!(notification_variant(&n), "warn");
        n.r#type = "custom.notice".to_string();
        n.severity = "error".to_string();
        assert_eq!(notification_variant(&n), "err");
        n.severity = "warning".to_string();
        assert_eq!(notification_variant(&n), "warn");
        n.severity = "info".to_string();
        assert_eq!(notification_variant(&n), "info");
    }

    #[core::prelude::v1::test]
    fn compact_path_and_clean_rest_match_ts() {
        assert_eq!(
            compact_notification_output_path(r"C:\a\b\c\out.log/"),
            "c/out.log"
        );
        assert_eq!(compact_notification_output_path("a/b"), "a/b");
        assert_eq!(clean_notification_rest(None), None);
        assert_eq!(clean_notification_rest(Some("")), None);
        assert_eq!(
            clean_notification_rest(Some(
                "Summary line\nTo recover or continue this subagent, call Agent(id=\"1\")"
            )),
            Some("Summary line".to_string())
        );
        assert_eq!(
            clean_notification_rest(Some(
                "To recover or continue this subagent, call Agent(id=\"1\")"
            )),
            None
        );
    }

    #[core::prelude::v1::test]
    fn parse_stock_body_preserves_reason_and_rest() {
        let body = "Wall time: 2.5 seconds\nBuild job failed. Reason: exit code 2\nSee logs";
        let parsed = parse_stock_notification_body(body).unwrap();
        assert_eq!(parsed.status, "failed");
        assert_eq!(parsed.description, "Build job");
        assert_eq!(parsed.wallTimeMs, Some(2500));
        assert_eq!(parsed.reason.as_deref(), Some("exit code 2"));
        assert_eq!(parsed.rest.as_deref(), Some("See logs"));

        let stopped =
            parse_stock_notification_body("Background process was stopped by user.\nTail")
                .unwrap();
        assert_eq!(stopped.status, "killed");
        assert_eq!(stopped.description, "");
        assert_eq!(stopped.userStopped, Some(true));
        assert_eq!(stopped.rest.as_deref(), Some("Tail"));

        let legacy = stock_notification_display(
            "Background agent timed out",
            "Researcher timed out: deadline exceeded.",
            "agent.timed_out",
        )
        .unwrap();
        assert_eq!(legacy.status, "timed_out");
        assert_eq!(legacy.description, "Researcher");
        assert_eq!(legacy.reason.as_deref(), Some("deadline exceeded"));

        let compat = parse_stock_notif("Background process failed", body, "failed").unwrap();
        assert_eq!(compat.reason.as_deref(), Some("exit code 2"));
        assert_eq!(compat.rest.as_deref(), Some("See logs"));
        assert_eq!(compat.wall_ms, Some(2500));
    }
}
