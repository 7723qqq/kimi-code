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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecondsDisplay {
    Auto,
    Always,
}

impl Default for SecondsDisplay {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DurationPrecision {
    Second,
    Minute,
}

impl Default for DurationPrecision {
    fn default() -> Self {
        Self::Second
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatDurationOptions {
    pub seconds_display: SecondsDisplay,
    pub precision: DurationPrecision,
    pub keep_zero_units: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DurationUnit {
    Days,
    Hours,
    Minutes,
    Seconds,
}

fn select_day_scale_units(days: u64, hours: u64, minutes: u64, seconds: u64) -> Vec<(DurationUnit, u64)> {
    [
        (DurationUnit::Days, days),
        (DurationUnit::Hours, hours),
        (DurationUnit::Minutes, minutes),
        (DurationUnit::Seconds, seconds),
    ]
    .into_iter()
    .filter(|(_, value)| *value > 0)
    .take(2)
    .collect()
}

fn select_sub_day_units(
    hours: u64,
    minutes: u64,
    seconds: u64,
    seconds_display: SecondsDisplay,
) -> Vec<(DurationUnit, u64)> {
    if hours > 0 {
        return if minutes > 0 {
            vec![(DurationUnit::Hours, hours), (DurationUnit::Minutes, minutes)]
        } else {
            vec![(DurationUnit::Hours, hours)]
        };
    }
    if minutes > 0 {
        return if seconds > 0 {
            vec![(DurationUnit::Minutes, minutes), (DurationUnit::Seconds, seconds)]
        } else {
            vec![(DurationUnit::Minutes, minutes)]
        };
    }
    if seconds > 0 || seconds_display == SecondsDisplay::Always {
        return vec![(DurationUnit::Seconds, seconds)];
    }
    Vec::new()
}

fn select_minute_precision_units(
    days: u64,
    hours: u64,
    minutes: u64,
    seconds: u64,
    keep_zero_units: bool,
    seconds_display: SecondsDisplay,
) -> Vec<(DurationUnit, u64)> {
    if days > 0 {
        let mut units = vec![(DurationUnit::Days, days)];
        if hours > 0 || keep_zero_units {
            units.push((DurationUnit::Hours, hours));
        }
        units.push((DurationUnit::Minutes, minutes));
        return units;
    }
    if hours > 0 {
        return if minutes > 0 || keep_zero_units {
            vec![(DurationUnit::Hours, hours), (DurationUnit::Minutes, minutes)]
        } else {
            vec![(DurationUnit::Hours, hours)]
        };
    }
    if minutes > 0 {
        return vec![(DurationUnit::Minutes, minutes)];
    }
    select_sub_day_units(0, minutes, seconds, seconds_display)
}

fn select_duration_units(total_seconds: u64, options: &FormatDurationOptions) -> Vec<(DurationUnit, u64)> {
    let days = total_seconds / 86_400;
    let hours = (total_seconds % 86_400) / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;
    if options.precision == DurationPrecision::Minute {
        return select_minute_precision_units(
            days,
            hours,
            minutes,
            seconds,
            options.keep_zero_units,
            options.seconds_display,
        );
    }
    if days > 0 {
        select_day_scale_units(days, hours, minutes, seconds)
    } else {
        select_sub_day_units(hours, minutes, seconds, options.seconds_display)
    }
}

fn duration_unit_ascii(unit: DurationUnit) -> &'static str {
    match unit {
        DurationUnit::Days => "d",
        DurationUnit::Hours => "h",
        DurationUnit::Minutes => "m",
        DurationUnit::Seconds => "s",
    }
}

fn duration_unit_zh(unit: DurationUnit) -> &'static str {
    match unit {
        DurationUnit::Days => "天",
        DurationUnit::Hours => "小时",
        DurationUnit::Minutes => "分钟",
        DurationUnit::Seconds => "秒",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DurationDisplayFlags {
    pub hours_display: &'static str,
    pub minutes_display: &'static str,
    pub seconds_display: &'static str,
}

fn is_chinese_locale(locale: &str) -> bool {
    locale.to_lowercase().starts_with("zh")
}

fn get_duration_formatter(
    locale: &str,
    style: &str,
    display: DurationDisplayFlags,
) -> Option<String> {
    let normalized = if is_chinese_locale(locale) { "zh-CN" } else { "en-US" };
    Some(format!(
        "{normalized}:{style}:{}:{}:{}",
        display.hours_display, display.minutes_display, display.seconds_display
    ))
}

fn resolve_display_flags(
    selected: &[(DurationUnit, u64)],
    total_seconds: u64,
    seconds_display: SecondsDisplay,
) -> DurationDisplayFlags {
    let has_zero = |unit: DurationUnit| selected.iter().any(|(k, v)| *k == unit && *v == 0);
    DurationDisplayFlags {
        hours_display: if has_zero(DurationUnit::Hours) { "always" } else { "auto" },
        minutes_display: if has_zero(DurationUnit::Minutes) { "always" } else { "auto" },
        seconds_display: if has_zero(DurationUnit::Seconds)
            || (total_seconds == 0 && seconds_display == SecondsDisplay::Always)
        {
            "always"
        } else {
            "auto"
        },
    }
}

fn is_numeric_part(part_type: &str) -> bool {
    part_type == "integer" || part_type == "fraction"
}

fn format_spaced_duration_parts(parts: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut prev_type: Option<&str> = None;
    for &(part_type, value) in parts {
        if (part_type == "unit" && prev_type.is_some_and(is_numeric_part))
            || (is_numeric_part(part_type) && prev_type == Some("unit"))
        {
            out.push(' ');
        }
        out.push_str(value);
        prev_type = Some(part_type);
    }
    out
}

pub fn format_duration(ms: f64, locale: &str, options: &FormatDurationOptions) -> String {
    let safe_ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
    let total_seconds = (safe_ms / 1000.0).floor() as u64;
    let selected = select_duration_units(total_seconds, options);
    if selected.is_empty() {
        return String::new();
    }
    let chinese = locale.to_lowercase().starts_with("zh");
    if chinese {
        selected
            .iter()
            .map(|(unit, value)| format!("{value} {}", duration_unit_zh(*unit)))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        selected
            .iter()
            .map(|(unit, value)| format!("{value}{}", duration_unit_ascii(*unit)))
            .collect::<Vec<_>>()
            .join("")
    }
}

pub fn format_duration_default(ms: f64, locale: &str) -> String {
    format_duration(ms, locale, &FormatDurationOptions::default())
}

pub fn formatDuration(ms: f64, locale: &str, options: &FormatDurationOptions) -> String {
    format_duration(ms, locale, options)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn opts_minute_keep_zero() -> FormatDurationOptions {
        FormatDurationOptions {
            seconds_display: SecondsDisplay::Auto,
            precision: DurationPrecision::Minute,
            keep_zero_units: true,
        }
    }

    #[core::prelude::v1::test]
    fn formats_fallback_units_in_en_and_zh() {
        assert_eq!(format_duration_default(297_000.0, "en"), "4m57s");
        assert_eq!(format_duration_default(2_877_480_000.0, "en"), "33d7h");
        assert_eq!(format_duration_default(297_000.0, "zh"), "4 分钟 57 秒");
        assert_eq!(format_duration_default(2_877_480_000.0, "zh-CN"), "33 天 7 小时");
        assert_eq!(format_duration_default(3_900_000.0, "zh"), "1 小时 5 分钟");
    }

    #[core::prelude::v1::test]
    fn carries_days_and_keeps_at_most_two_non_zero_units() {
        assert_eq!(format_duration_default(999.0, "en"), "");
        assert_eq!(format_duration_default(60_000.0, "en"), "1m");
        assert_eq!(format_duration_default(3_600_000.0, "en"), "1h");
        assert_eq!(format_duration_default(86_399_999.0, "en"), "23h59m");
        assert_eq!(format_duration_default(86_400_000.0, "en"), "1d");
        assert_eq!(
            format_duration_default((3.0 * 86_400.0 + 5.0 * 60.0) * 1000.0, "en"),
            "3d5m"
        );
        assert_eq!(
            format_duration_default((3.0 * 86_400.0 + 5.0 * 60.0) * 1000.0, "zh"),
            "3 天 5 分钟"
        );
        assert_eq!(
            format_duration_default((86_400.0 + 45.0) * 1000.0, "en"),
            "1d45s"
        );
    }

    #[core::prelude::v1::test]
    fn clamps_invalid_inputs_and_supports_always_seconds() {
        assert_eq!(format_duration_default(-5_000.0, "en"), "");
        assert_eq!(format_duration_default(f64::NAN, "zh"), "");
        assert_eq!(format_duration_default(f64::INFINITY, "en"), "");
        let always = FormatDurationOptions {
            seconds_display: SecondsDisplay::Always,
            ..Default::default()
        };
        assert_eq!(format_duration(0.0, "en", &always), "0s");
        assert_eq!(format_duration(180_000.0, "en", &always), "3m");
        assert_eq!(format_duration(420.0, "zh", &always), "0 秒");
    }

    #[core::prelude::v1::test]
    fn supports_minute_precision_and_zero_unit_retention() {
        let options = opts_minute_keep_zero();
        assert_eq!(
            format_duration((3.0 * 86_400.0 + 4.0 * 60.0 + 59.0) * 1000.0, "en", &options),
            "3d0h4m"
        );
        assert_eq!(
            format_duration((3.0 * 86_400.0 + 4.0 * 60.0 + 59.0) * 1000.0, "zh", &options),
            "3 天 0 小时 4 分钟"
        );
        assert_eq!(
            format_duration((86_400.0 + 2.0 * 3600.0 + 10.0 * 60.0) * 1000.0, "en", &options),
            "1d2h10m"
        );
        assert_eq!(
            format_duration(4.0 * 3_600_000.0, "en", &options),
            "4h0m"
        );
        assert_eq!(
            format_duration(4.0 * 3_600_000.0, "zh", &options),
            "4 小时 0 分钟"
        );
        assert_eq!(
            format_duration(45.0 * 60_000.0, "zh", &options),
            "45 分钟"
        );
        assert_eq!(
            format_duration((30.0 * 60.0 + 45.0) * 1000.0, "en", &options),
            "30m"
        );
        assert_eq!(
            format_duration((30.0 * 60.0 + 45.0) * 1000.0, "zh", &options),
            "30 分钟"
        );
        assert_eq!(format_duration(30_000.0, "en", &options), "30s");
    }

    #[core::prelude::v1::test]
    fn camel_case_alias_matches_snake_case() {
        let options = FormatDurationOptions::default();
        assert_eq!(
            formatDuration(297_000.0, "en", &options),
            format_duration(297_000.0, "en", &options)
        );
    }
}
