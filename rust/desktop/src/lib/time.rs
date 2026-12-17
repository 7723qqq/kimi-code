// Local/UTC civil-time helpers.

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_iso_secs(iso: &str) -> Option<i64> {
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

fn fmt_relative(iso: &str, locale: Locale) -> String {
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

fn local_day_key(ms: i64) -> String {
    let (y, m, d, _, _) = local_civil_from_unix_secs(ms.div_euclid(1000));
    format!("{y:04}-{m:02}-{d:02}")
}

fn browser_day_label(day: &str, locale: &str) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let today = local_day_key(now_ms);
    let (ny, nm, nd, _, _) = local_civil_from_unix_secs(now_ms.div_euclid(1000));
    let (yy, ym, yd) = epoch_to_ymd((days_from_civil(ny, nm as i64, nd as i64) - 1) * 86400);
    let yesterday = format!("{yy:04}-{ym:02}-{yd:02}");
    if day == today {
        if locale == "en" { "Today".to_string() } else { "今天".to_string() }
    } else if day == yesterday {
        if locale == "en" { "Yesterday".to_string() } else { "昨天".to_string() }
    } else {
        day.to_string()
    }
}

fn format_epoch_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y_base = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y_base + 1 } else { y_base };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", tod / 3600, (tod % 3600) / 60)
}

fn epoch_to_ymd(secs: i64) -> (i64, u32, u32) {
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

fn utc_civil(secs: i64) -> (i64, u32, u32, u32, u32) {
    let (y, m, d) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86400);
    (y, m, d, (tod / 3600) as u32, ((tod % 3600) / 60) as u32)
}

fn local_civil_from_unix_secs(secs: i64) -> (i64, u32, u32, u32, u32) {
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

#[cfg(windows)]
fn local_civil_windows(secs: i64) -> Option<(i64, u32, u32, u32, u32)> {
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
fn local_utc_offset_secs_windows() -> Option<i64> {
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

fn msg_time_label(iso: &str, locale: Locale) -> String {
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

fn time_hhmm(iso: &str) -> String {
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
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_iso_secs(iso: &str) -> Option<i64> {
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

fn fmt_relative(iso: &str, locale: Locale) -> String {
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

fn local_day_key(ms: i64) -> String {
    let (y, m, d, _, _) = local_civil_from_unix_secs(ms.div_euclid(1000));
    format!("{y:04}-{m:02}-{d:02}")
}

fn browser_day_label(day: &str, locale: &str) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let today = local_day_key(now_ms);
    let (ny, nm, nd, _, _) = local_civil_from_unix_secs(now_ms.div_euclid(1000));
    let (yy, ym, yd) = epoch_to_ymd((days_from_civil(ny, nm as i64, nd as i64) - 1) * 86400);
    let yesterday = format!("{yy:04}-{ym:02}-{yd:02}");
    if day == today {
        if locale == "en" { "Today".to_string() } else { "今天".to_string() }
    } else if day == yesterday {
        if locale == "en" { "Yesterday".to_string() } else { "昨天".to_string() }
    } else {
        day.to_string()
    }
}

fn format_epoch_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y_base = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y_base + 1 } else { y_base };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", tod / 3600, (tod % 3600) / 60)
}

fn epoch_to_ymd(secs: i64) -> (i64, u32, u32) {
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

fn utc_civil(secs: i64) -> (i64, u32, u32, u32, u32) {
    let (y, m, d) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86400);
    (y, m, d, (tod / 3600) as u32, ((tod % 3600) / 60) as u32)
}

fn local_civil_from_unix_secs(secs: i64) -> (i64, u32, u32, u32, u32) {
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

#[cfg(windows)]
fn local_civil_windows(secs: i64) -> Option<(i64, u32, u32, u32, u32)> {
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
fn local_utc_offset_secs_windows() -> Option<i64> {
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

fn msg_time_label(iso: &str, locale: Locale) -> String {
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

fn time_hhmm(iso: &str) -> String {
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
