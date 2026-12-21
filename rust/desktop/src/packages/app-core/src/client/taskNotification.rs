//! Ported from apps/desktop/src/main/app-core/client/taskNotification.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;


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
    let nl = body.find('\n');
    let first = (match nl {
        Some(i) => &body[..i],
        None => body,
    })
    .trim();
    let lower = first.to_lowercase();
    let Some(rest) = lower.strip_prefix("wall time:") else {
        return (None, body);
    };
    let num = rest
        .trim()
        .trim_end_matches("seconds")
        .trim_end_matches("second")
        .trim();
    let Ok(secs) = num.parse::<f64>() else {
        return (None, body);
    };
    let ms = (secs * 1000.0).round();
    if !ms.is_finite() || ms < 0.0 {
        return (None, body);
    }
    (
        Some(ms as u64),
        match nl {
            Some(i) => &body[i + 1..],
            None => "",
        },
    )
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

pub struct StockNotif {
    pub description: String,
    pub user_stopped: bool,
    pub wall_ms: Option<u64>,
}

pub fn parse_stock_notif(title: &str, body: &str, status: &str) -> Option<StockNotif> {
    if !notif_is_stock_title(title) {
        return None;
    }
    let (wall_ms, content) = split_notif_wall_time(body);
    if wall_ms.is_some() && content.trim().is_empty() {
        return None;
    }
    let first = content.lines().next().unwrap_or("").trim();
    let (head, _reason) = match first.split_once(". Reason: ") {
        Some((h, r)) => (h, Some(r.to_string())),
        None => (first.strip_suffix('.').unwrap_or(first), None),
    };
    let (mut description, parsed_status, user_stopped) =
        if let Some(w) = ["timed out", "completed", "failed", "lost"]
            .iter()
            .find(|w| head.ends_with(&format!(" {w}")))
        {
            let d = &head[..head.len() - w.len() - 1];
            if d.is_empty() {
                return None;
            }
            (
                d.to_string(),
                if *w == "timed out" { "timed_out" } else { w },
                false,
            )
        } else if let Some(idx) = head.rfind(" was stopped by user") {
            (head[..idx].to_string(), "killed", true)
        } else if let Some(idx) = head.rfind(" was stopped") {
            (head[..idx].to_string(), "killed", false)
        } else if first.ends_with('.') {
            let trimmed = first.strip_suffix('.').unwrap_or(first);
            let mut found: Option<(String, &'static str)> = None;
            for w in ["was killed", "timed out", "completed", "failed", "lost"] {
                let pat = format!(" {w}: ");
                if let Some(idx) = trimmed.find(&pat) {
                    if idx > 0 {
                        found = Some((
                            trimmed[..idx].to_string(),
                            match w {
                                "was killed" => "killed",
                                "timed out" => "timed_out",
                                other => match other {
                                    "completed" => "completed",
                                    "failed" => "failed",
                                    _ => "lost",
                                },
                            },
                        ));
                        break;
                    }
                }
            }
            match found {
                Some((d, s)) => (d, s, false),
                None => return None,
            }
        } else {
            return None;
        };
    if parsed_status != status {
        return None;
    }
    if description == "Background process" || description == "Background agent" {
        description = String::new();
    }
    Some(StockNotif {
        description,
        user_stopped,
        wall_ms,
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

// NotificationCard.vue helpers (app-core/client/taskNotification.ts):
// status from the notification_type suffix, wall time from the body's
// first line, stock "Background …" body parsing for the subject line.

pub fn notif_status_of(item: &Value) -> &'static str {
    let ty = item
        .get("notification_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    for s in ["completed", "failed", "timed_out", "killed", "lost"] {
        if ty.ends_with(&format!(".{s}")) {
            return match s {
                "completed" => "completed",
                "failed" => "failed",
                "timed_out" => "timed_out",
                "killed" => "killed",
                _ => "lost",
            };
        }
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
