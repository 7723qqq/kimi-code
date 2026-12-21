//! Port of `packages/app-core/src/lib/formatDuration.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn fmt_relative(iso: &str, locale: Locale) -> String {
    let Some(then) = parse_iso_secs(iso) else {
        return iso.to_string();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(then);
    let diff_s = (now - then) as f64;
    let diff_h = diff_s / 3600.0;
    let diff_d = diff_s / 86400.0;
    if diff_s < 60.0 {
        t(locale, "sessions.justNow").into()
    } else if diff_h < 1.0 {
        format!("{}m", (diff_s / 60.0).round() as i64)
    } else if diff_h < 24.0 {
        format!("{}h", diff_h.round() as i64)
    } else if diff_d < 7.0 {
        format!("{}d", diff_d.round() as i64)
    } else if diff_d < 30.0 {
        format!("{}w", (diff_d / 7.0).round() as i64)
    } else if diff_d < 365.0 {
        format!("{}mo", (diff_d / 30.0).round() as i64)
    } else {
        format!("{}y", (diff_d / 365.0).round() as i64)
    }
}

pub fn format_idle_duration(idle_secs: i64) -> String {
    let minutes = (idle_secs / 60).max(1);
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        let rest = minutes % 60;
        return if rest == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {rest}m")
        };
    }
    let days = hours / 24;
    let rest_h = hours % 24;
    format!("{days}d {rest_h}h")
}

pub fn format_duration_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 {
        if s == 0 {
            String::new()
        } else {
            format!("{s}s")
        }
    } else if s < 3600 {
        let m = s / 60;
        let rest = s % 60;
        if rest == 0 {
            format!("{m}m")
        } else {
            format!("{m}m{rest}s")
        }
    } else {
        let h = s / 3600;
        let m = (s % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h{m}m")
        }
    }
}
