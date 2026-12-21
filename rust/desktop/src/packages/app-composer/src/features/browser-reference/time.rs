//! Port of packages/app-composer/src/features/browser-reference/time.ts.

use crate::packages::app_core::src::lib::format_zoned_date_time::local_civil_from_unix_secs;

pub fn browser_capture_time(value: &str) -> String {
    let date = parse_js_date_ms(value.trim());
    let secs = (date / 1000.0).floor() as i64;
    let (year, month, day, hour, minute) = local_civil_from_unix_secs(secs);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn parse_js_date_ms(value: &str) -> f64 {
    if let Ok(ms) = value.parse::<f64>() {
        return if ms.is_finite() { ms } else { f64::NAN };
    }
    let (date_part, rest) = match value.split_once(['T', ' ']) {
        Some(pair) => pair,
        None => {
            let Some((year, month, day)) = parse_date(value) else {
                return f64::NAN;
            };
            return days_from_civil(year, month, day) as f64 * 86_400_000.0;
        }
    };
    let Some((year, month, day)) = parse_date(date_part) else {
        return f64::NAN;
    };
    let (time_part, zone_offset) = split_zone(rest);
    let mut pieces = time_part.split(':');
    let Some(hour) = pieces.next().and_then(|p| p.parse::<f64>().ok()) else {
        return f64::NAN;
    };
    let minute = pieces.next().and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0);
    let second = pieces
        .next()
        .and_then(|piece| {
            let mut split = piece.splitn(2, '.');
            let whole: f64 = split.next()?.parse().ok()?;
            let fraction = split
                .next()
                .and_then(|digits| format!("0.{digits}").parse::<f64>().ok())
                .unwrap_or(0.0);
            Some(whole + fraction)
        })
        .unwrap_or(0.0);
    let civil_epoch = days_from_civil(year, month, day) as f64 * 86_400.0
        + hour * 3600.0
        + minute * 60.0
        + second;
    let utc_epoch = match zone_offset {
        Some(offset) => civil_epoch - offset,
        None => {
            let mut guess = civil_epoch;
            for _ in 0..2 {
                let local = local_civil_from_unix_secs(guess.floor() as i64);
                let local_epoch = days_from_civil(local.0, local.1, local.2) as f64 * 86_400.0
                    + local.3 as f64 * 3600.0
                    + local.4 as f64 * 60.0;
                let offset = local_epoch - guess.floor();
                guess = civil_epoch - offset;
            }
            guess
        }
    };
    utc_epoch * 1000.0
}

fn parse_date(date: &str) -> Option<(i64, u32, u32)> {
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

fn split_zone(rest: &str) -> (&str, Option<f64>) {
    let trimmed = rest.trim_end();
    if let Some(stripped) = trimmed.strip_suffix(['Z', 'z']) {
        return (stripped, Some(0.0));
    }
    if let Some(index) = trimmed.rfind(['+', '-']) {
        let (time, zone) = trimmed.split_at(index);
        let zone = &zone[1..];
        let mut parts = zone.split(':');
        if let Some(hours) = parts.next().and_then(|p| p.parse::<f64>().ok()) {
            let minutes = parts.next().and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0);
            let sign = if trimmed.as_bytes().get(index) == Some(&b'-') { -1.0 } else { 1.0 };
            return (time, Some(sign * (hours * 3600.0 + minutes * 60.0)));
        }
    }
    (trimmed, None)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_capture_times() {
        assert_eq!(browser_capture_time("0").len(), 16);
        assert_eq!(browser_capture_time("1700000000000").len(), 16);
        assert!(parse_js_date_ms("2024-01-02T03:04:05Z").is_finite());
        assert_eq!(parse_js_date_ms("1970-01-01T00:00:00Z"), 0.0);
        assert_eq!(parse_js_date_ms("1970-01-01T08:00:00+08:00"), 0.0);
        assert_eq!(parse_js_date_ms("1970-01-01"), 0.0);
        assert!(parse_js_date_ms("not a date").is_nan());
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }
}