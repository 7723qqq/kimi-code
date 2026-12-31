//! Port of `packages/app-core/src/lib/formatZonedDateTime.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn utc_civil(secs: i64) -> (i64, u32, u32, u32, u32) {
    let (y, m, d) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86400);
    (y, m, d, (tod / 3600) as u32, ((tod % 3600) / 60) as u32)
}

#[cfg(windows)]
pub fn local_civil_windows(secs: i64) -> Option<(i64, u32, u32, u32, u32)> {
    #[repr(C)]
    #[allow(dead_code)]
    struct WinSystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[repr(C)]
    #[allow(dead_code)]
    struct WinFileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(
            file_time: *const WinFileTime,
            local: *mut WinSystemTime,
        ) -> i32;
    }
    // SystemTimeToLocalFileTime is not exported by this SDK's kernel32.lib
    // (LNK2019), so convert via FILETIME arithmetic instead: add the
    // current zone offset (GetTimeZoneInformation bias) to the UTC
    // FILETIME, then FileTimeToSystemTime. DST follows the offset
    // helper's current-period bias, same limitation as the fallback.
    let offset = local_utc_offset_secs_windows()?;
    let ft100 = (secs + 11_644_473_600 + offset).checked_mul(10_000_000)?;
    if ft100 < 0 {
        return None;
    }
    let utc_ft = WinFileTime {
        low: ft100 as u32,
        high: (ft100 >> 32) as u32,
    };
    let mut local = WinSystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    unsafe {
        if FileTimeToSystemTime(&utc_ft, &mut local) == 0 {
            return None;
        }
    }
    Some((
        local.year as i64,
        local.month as u32,
        local.day as u32,
        local.hour as u32,
        local.minute as u32,
    ))
}

#[cfg(windows)]
pub fn local_utc_offset_secs_windows() -> Option<i64> {
    #[repr(C)]
    #[allow(dead_code)]
    struct WinSystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[repr(C)]
    #[allow(dead_code)]
    struct WinTimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: WinSystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: WinSystemTime,
        daylight_bias: i32,
    }
    unsafe extern "system" {
        fn GetTimeZoneInformation(info: *mut WinTimeZoneInformation) -> u32;
    }
    let zero_time = WinSystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    let mut info = WinTimeZoneInformation {
        bias: 0,
        standard_name: [0; 32],
        standard_date: zero_time,
        standard_bias: 0,
        daylight_name: [0; 32],
        daylight_date: WinSystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        },
        daylight_bias: 0,
    };
    let kind = unsafe { GetTimeZoneInformation(&mut info) };
    if kind > 2 {
        return None;
    }
    let extra = if kind == 2 {
        info.daylight_bias
    } else if kind == 1 {
        info.standard_bias
    } else {
        0
    };
    Some(-((info.bias + extra) as i64) * 60)
}

pub fn epoch_to_ymd(secs: i64) -> (i64, u32, u32) {
    let days = secs.div_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let yb = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { yb + 1 } else { yb }, m, d)
}

pub fn local_civil_from_unix_secs(secs: i64) -> (i64, u32, u32, u32, u32) {
    #[cfg(windows)]
    {
        if let Some(local) = local_civil_windows(secs) {
            return local;
        }
        if let Some(offset) = local_utc_offset_secs_windows() {
            return utc_civil(secs + offset);
        }
    }
    // Non-Windows keeps the previous UTC basis: no local timezone conversion.
    utc_civil(secs)
}

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_digits(bytes: &[u8], start: usize, len: usize) -> Option<i64> {
    if start + len > bytes.len() || !bytes[start..start + len].iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(&bytes[start..start + len]).ok()?.parse().ok()
}

fn parse_wall_datetime(value: &str) -> Option<(i64, u32, u32, u32, u32)> {
    let trimmed = value.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 16 {
        return None;
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b' ')
        || bytes[13] != b':'
    {
        return None;
    }
    let year = parse_digits(bytes, 0, 4)?;
    let month = parse_digits(bytes, 5, 2)?;
    let day = parse_digits(bytes, 8, 2)?;
    let hour = parse_digits(bytes, 11, 2)?;
    let minute = parse_digits(bytes, 14, 2)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
    {
        return None;
    }
    let mut pos = 16usize;
    let mut second = 0i64;
    if bytes.get(pos) == Some(&b':') {
        second = parse_digits(bytes, pos + 1, 2)?;
        if !(0..=59).contains(&second) {
            return None;
        }
        pos += 3;
    }
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        let fraction_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == fraction_start {
            return None;
        }
    }
    match bytes.get(pos).copied() {
        None => {}
        Some(b'Z' | b'z') => {
            pos += 1;
            if pos != bytes.len() {
                return None;
            }
        }
        Some(b'+' | b'-') => {
            pos += 1;
            let offset_hour = parse_digits(bytes, pos, 2)?;
            pos += 2;
            let offset_minute = if bytes.get(pos) == Some(&b':') {
                let minute = parse_digits(bytes, pos + 1, 2)?;
                pos += 3;
                minute
            } else if pos + 2 <= bytes.len() {
                let minute = parse_digits(bytes, pos, 2)?;
                pos += 2;
                minute
            } else {
                0
            };
            if !(0..=23).contains(&offset_hour) || !(0..=59).contains(&offset_minute) {
                return None;
            }
            if pos != bytes.len() {
                return None;
            }
        }
        _ => return None,
    }
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(utc_civil(secs))
}

pub fn format_zoned_date_time(locale: &str, value: &str) -> String {
    let Some((year, month, day, hour, minute)) = parse_wall_datetime(value) else {
        return value.to_string();
    };
    if locale.to_lowercase().starts_with("zh") {
        format!("{year}年{month}月{day}日 {hour:02}:{minute:02}")
    } else {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let month_name = MONTHS
            .get((month as usize).saturating_sub(1))
            .copied()
            .unwrap_or("Jan");
        format!("{month_name} {day}, {year}, {hour:02}:{minute:02}")
    }
}

pub fn formatZonedDateTime(locale: &str, value: &str) -> String {
    format_zoned_date_time(locale, value)
}

pub fn parse_iso_secs(iso: &str) -> Option<i64> {
    let b = iso.as_bytes();
    if b.len() < 19 {
        return None;
    }
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') || b.get(10) != Some(&b'T') && b.get(10) != Some(&b' ') {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> {
        iso.get(from..from + len)?.parse().ok()
    };
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    let hour = num(11, 2)?;
    let minute = num(14, 2)?;
    let second = num(17, 2)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let days = days_from_civil(num(0, 4)?, month, day);
    let local_secs = days * 86400 + hour * 3600 + minute * 60 + second;
    let rest = iso.get(19..).unwrap_or("");
    let offset_secs: i64 = if rest.is_empty() || rest.starts_with('Z') || rest.starts_with('z') {
        0
    } else if let Some(sign) = rest.strip_prefix('+').map(|_| 1i64).or_else(|| rest.strip_prefix('-').map(|_| -1i64)) {
        let digits: String = rest[1..].chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() < 2 {
            return None;
        }
        let oh: i64 = digits[..2].parse().ok()?;
        let om: i64 = if digits.len() >= 4 { digits[2..4].parse().ok()? } else { 0 };
        if oh > 23 || om > 59 {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    } else {
        0
    };
    Some(local_secs - offset_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formatter_keeps_wall_clock_for_positive_and_negative_offsets() {
        assert_eq!(
            format_zoned_date_time("en", "2026-09-19T15:44:00.000+08:00"),
            "Sep 19, 2026, 15:44"
        );
        assert_eq!(
            format_zoned_date_time("zh", "2026-09-19T15:44:00.000+08:00"),
            "2026年9月19日 15:44"
        );
        assert_eq!(
            format_zoned_date_time("en", "2026-09-19T06:05:00.000-07:00"),
            "Sep 19, 2026, 06:05"
        );
        assert_eq!(
            format_zoned_date_time("zh", "2026-09-19T06:05:00.000-07:00"),
            "2026年9月19日 06:05"
        );
    }

    #[core::prelude::v1::test]
    fn formatter_accepts_compact_offsets_and_z_suffix() {
        assert_eq!(
            format_zoned_date_time("en", "2026-09-19T15:44:00+0830"),
            "Sep 19, 2026, 15:44"
        );
        assert_eq!(
            format_zoned_date_time("en", "2026-09-19T23:10:00Z"),
            "Sep 19, 2026, 23:10"
        );
        assert_eq!(
            format_zoned_date_time("en", "2026-09-20T00:30:00.000+13:00"),
            "Sep 20, 2026, 00:30"
        );
        assert_eq!(
            format_zoned_date_time("en", "2026-09-19T23:30:00.000-11:00"),
            "Sep 19, 2026, 23:30"
        );
    }

    #[core::prelude::v1::test]
    fn returns_unparseable_input_unchanged() {
        assert_eq!(format_zoned_date_time("en", "not a date"), "not a date");
        assert_eq!(format_zoned_date_time("en", ""), "");
        assert_eq!(
            formatZonedDateTime("zh", "2026-09-19T15:44:00+08:00"),
            "2026年9月19日 15:44"
        );
    }
}
