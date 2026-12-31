//! Port of `packages/app-core/src/lib/formatMessageTime.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn msg_time_label(iso: &str, locale: Locale) -> String {
    // formatMessageTime.ts: unparseable input is returned unchanged.
    let Some(secs) = parse_iso_secs(iso) else {
        return iso.to_string();
    };
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(secs);
    let (y, m, d, hh, mm) = local_civil_from_unix_secs(secs);
    let hhmm = format!("{hh:02}:{mm:02}");
    let (ny, nm, nd, _, _) = local_civil_from_unix_secs(now_secs);
    if (y, m, d) == (ny, nm, nd) {
        return hhmm;
    }
    let yesterday = epoch_to_ymd((days_from_civil(ny, nm as i64, nd as i64) - 1) * 86400);
    if (y, m, d) == yesterday {
        return tr_fmt_named(locale, "昨天 {hhmm}", &[("hhmm", hhmm.to_string())]);
    }
    if y == ny {
        format!("{m:02}-{d:02} {hhmm}")
    } else {
        format!("{y:04}-{m:02}-{d:02} {hhmm}")
    }
}

pub fn time_hhmm(iso: &str) -> String {
    if let Some(secs) = parse_iso_secs(iso) {
        let (_, _, _, hh, mm) = local_civil_from_unix_secs(secs);
        return format!("{hh:02}:{mm:02}");
    }
    if iso.len() >= 16 {
        if let Some(s) = iso.get(11..16) {
            return s.to_string();
        }
    }
    iso.to_string()
}

pub fn format_message_time(iso: &str, yesterday_label: &str) -> String {
    let Some(secs) = parse_iso_secs(iso) else {
        return iso.to_string();
    };
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(secs);
    let (y, m, d, hh, mm) = local_civil_from_unix_secs(secs);
    let hhmm = format!("{hh:02}:{mm:02}");
    let (ny, nm, nd, _, _) = local_civil_from_unix_secs(now_secs);
    if (y, m, d) == (ny, nm, nd) {
        return hhmm;
    }
    let yesterday = epoch_to_ymd((days_from_civil(ny, nm as i64, nd as i64) - 1) * 86400);
    if (y, m, d) == yesterday {
        return format!("{yesterday_label} {hhmm}");
    }
    if y == ny {
        format!("{m:02}-{d:02} {hhmm}")
    } else {
        format!("{y:04}-{m:02}-{d:02} {hhmm}")
    }
}
