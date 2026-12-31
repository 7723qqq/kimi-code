//! Port of `packages/product/src/resource-configs/common/rules.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

use serde_json::Value;

use super::audience::{meets_resource_config_audience, ResourceConfigAudience};

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/common/rules.ts";
pub const TS_LINES: usize = 123;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceConfigDisplay {
    Always,
    Once,
    Cooldown,
}

impl ResourceConfigDisplay {
    pub fn as_str(&self) -> &'static str {
        match self {
            ResourceConfigDisplay::Always => "always",
            ResourceConfigDisplay::Once => "once",
            ResourceConfigDisplay::Cooldown => "cooldown",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResourceConfigRules {
    pub min_version: Option<String>,
    pub max_version: Option<String>,
    pub exact_version: Option<String>,
    pub systems: Option<Vec<String>>,
    pub start_time: Option<f64>,
    pub end_time: Option<f64>,
    pub audience: Value,
    pub display: ResourceConfigDisplay,
    pub ttl_hours: Option<f64>,
}

impl Default for ResourceConfigRules {
    fn default() -> Self {
        Self {
            min_version: None,
            max_version: None,
            exact_version: None,
            systems: None,
            start_time: None,
            end_time: None,
            audience: Value::Null,
            display: ResourceConfigDisplay::Always,
            ttl_hours: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResourceConfigContext {
    pub client_version: String,
    pub system: String,
    pub audience: ResourceConfigAudience,
    pub now: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceConfigShownRecord {
    pub last_shown_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceConfigShownState {
    pub version: i64,
    pub shown: BTreeMap<String, ResourceConfigShownRecord>,
}

impl Default for ResourceConfigShownState {
    fn default() -> Self {
        Self { version: 1, shown: BTreeMap::new() }
    }
}

pub const DEFAULT_RESOURCE_CONFIG_TTL_HOURS: f64 = 24.0;
const HOUR_MS: f64 = 60.0 * 60.0 * 1000.0;

pub fn non_empty_string(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

pub fn trimmed_text(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn parse_resource_config_systems(value: Option<&Value>) -> Option<Vec<String>> {
    let items = value?.as_array()?;
    let systems: Vec<String> = items
        .iter()
        .map(|entry| entry.as_str().map(|s| s.trim().to_lowercase()).unwrap_or_default())
        .filter(|entry| !entry.is_empty())
        .collect();
    if systems.is_empty() {
        None
    } else {
        Some(systems)
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(year) { 29 } else { 28 },
        _ => 0,
    }
}

pub fn parse_iso_time_ms(raw: &str) -> Option<f64> {
    let input = raw.trim();
    if input.is_empty() {
        return None;
    }
    let mut text = input;
    let mut offset_minutes: i64 = 0;
    if let Some(stripped) = text.strip_suffix('Z') {
        text = stripped;
    } else if text.len() > 6 {
        let tail = &text[text.len() - 6..];
        let bytes = tail.as_bytes();
        if (bytes[0] == b'+' || bytes[0] == b'-') && bytes[3] == b':' {
            let sign = if bytes[0] == b'-' { -1 } else { 1 };
            let oh: i64 = tail[1..3].parse().ok()?;
            let om: i64 = tail[4..6].parse().ok()?;
            if oh > 23 || om > 59 {
                return None;
            }
            offset_minutes = sign * (oh * 60 + om);
            text = &text[..text.len() - 6];
        }
    }
    let (date_part, time_part) = match text.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (text, None),
    };
    let date_fields: Vec<&str> = date_part.split('-').collect();
    if date_fields.len() != 3 || date_fields[0].is_empty() {
        return None;
    }
    let year: i64 = date_fields[0].parse().ok()?;
    let month: i64 = date_fields[1].parse().ok()?;
    let day: i64 = date_fields[2].parse().ok()?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let mut hour = 0i64;
    let mut minute = 0i64;
    let mut second = 0i64;
    let mut milli = 0i64;
    if let Some(time) = time_part {
        let time_fields: Vec<&str> = time.split(':').collect();
        if time_fields.len() < 2 || time_fields.len() > 3 {
            return None;
        }
        hour = time_fields[0].parse().ok()?;
        minute = time_fields[1].parse().ok()?;
        let seconds_field = time_fields.get(2).copied().unwrap_or("0");
        let (sec_text, frac_text) = match seconds_field.split_once('.') {
            Some((s, f)) => (s, Some(f)),
            None => (seconds_field, None),
        };
        second = sec_text.parse().ok()?;
        if let Some(frac) = frac_text {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut digits: String = frac.chars().take(3).collect();
            while digits.len() < 3 {
                digits.push('0');
            }
            milli = digits.parse().ok()?;
        }
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
    }
    let days = days_from_civil(year, month, day);
    let ms = days * 86_400_000
        + hour * 3_600_000
        + minute * 60_000
        + second * 1_000
        + milli
        - offset_minutes * 60_000;
    Some(ms as f64)
}

pub fn format_iso_utc_ms(ms: f64) -> String {
    let total = ms.trunc() as i64;
    let days = total.div_euclid(86_400_000);
    let rem = total.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3_600_000;
    let minute = (rem % 3_600_000) / 60_000;
    let second = (rem % 60_000) / 1_000;
    let milli = rem % 1_000;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z"
    )
}

fn normalize_utc_date(value: &str) -> String {
    if value.ends_with('Z') {
        return value.to_string();
    }
    if value.len() >= 6 {
        let tail = &value[value.len() - 6..];
        let bytes = tail.as_bytes();
        if (bytes[0] == b'+' || bytes[0] == b'-') && bytes[3] == b':' {
            return value.to_string();
        }
    }
    format!("{value}Z")
}

pub fn parse_resource_config_time(value: Option<&Value>) -> Option<f64> {
    let text = value?.as_str()?;
    if text.is_empty() {
        return None;
    }
    let normalized = normalize_utc_date(text);
    parse_iso_time_ms(&normalized)
}

pub fn parse_resource_config_display(value: Option<&Value>) -> ResourceConfigDisplay {
    match value.and_then(Value::as_str) {
        Some("once") => ResourceConfigDisplay::Once,
        Some("cooldown") => ResourceConfigDisplay::Cooldown,
        _ => ResourceConfigDisplay::Always,
    }
}

pub fn parse_resource_config_ttl_hours(value: Option<&Value>) -> f64 {
    match value.and_then(Value::as_f64) {
        Some(hours) if hours.is_finite() && hours > 0.0 => hours,
        _ => DEFAULT_RESOURCE_CONFIG_TTL_HOURS,
    }
}

fn meets_version_constraint(
    constraint: Option<&str>,
    client_version: &str,
    compare: fn(&semver::Version, &semver::Version) -> bool,
) -> bool {
    let Some(constraint) = constraint else { return true };
    let Ok(target) = semver::Version::parse(constraint) else { return false };
    let Ok(current) = semver::Version::parse(client_version) else { return false };
    compare(&current, &target)
}

fn meets_system(systems: Option<&Vec<String>>, system: &str) -> bool {
    match systems {
        None => true,
        Some(list) => list.iter().any(|entry| entry == system),
    }
}

fn is_within_window(start: Option<f64>, end: Option<f64>, now: f64) -> bool {
    if let Some(start) = start {
        if now < start {
            return false;
        }
    }
    if let Some(end) = end {
        if now > end {
            return false;
        }
    }
    true
}

pub fn meets_resource_config_rules(rules: &ResourceConfigRules, context: &ResourceConfigContext) -> bool {
    meets_version_constraint(rules.min_version.as_deref(), &context.client_version, |c, t| c >= t)
        && meets_version_constraint(rules.max_version.as_deref(), &context.client_version, |c, t| c < t)
        && meets_version_constraint(rules.exact_version.as_deref(), &context.client_version, |c, t| c == t)
        && meets_system(rules.systems.as_ref(), &context.system)
        && is_within_window(rules.start_time, rules.end_time, context.now)
        && meets_resource_config_audience(&rules.audience, &context.audience)
}

pub fn should_display_resource_config_item(
    id: &str,
    rules: &ResourceConfigRules,
    state: &ResourceConfigShownState,
    now: f64,
) -> bool {
    if rules.display == ResourceConfigDisplay::Always {
        return true;
    }
    let raw = state.shown.get(id).map(|record| record.last_shown_at.as_str());
    let last_shown_at = raw.and_then(|text| parse_iso_time_ms(text));
    let Some(last_shown_at) = last_shown_at else {
        return true;
    };
    if rules.display == ResourceConfigDisplay::Once {
        return false;
    }
    let ttl_hours = rules.ttl_hours.unwrap_or_else(|| parse_resource_config_ttl_hours(None));
    now - last_shown_at >= ttl_hours * HOUR_MS
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(display: ResourceConfigDisplay, ttl_hours: Option<f64>) -> ResourceConfigRules {
        ResourceConfigRules { display, ttl_hours, ..Default::default() }
    }

    fn shown(id: &str, at: &str) -> ResourceConfigShownState {
        let mut shown = BTreeMap::new();
        shown.insert(id.to_string(), ResourceConfigShownRecord { last_shown_at: at.to_string() });
        ResourceConfigShownState { version: 1, shown }
    }

    #[core::prelude::v1::test]
    fn parses_dates_and_iso_format() {
        let ms = parse_iso_time_ms("2026-06-16T12:00:00.000Z").unwrap();
        assert_eq!(format_iso_utc_ms(ms), "2026-06-16T12:00:00.000Z");
        let offset = parse_iso_time_ms("2026-06-15T12:00:00+08:00").unwrap();
        assert_eq!(format_iso_utc_ms(offset), "2026-06-15T04:00:00.000Z");
        let naive = parse_resource_config_time(Some(&json!("2026-06-15T04:00:00"))).unwrap();
        assert_eq!(naive, parse_iso_time_ms("2026-06-15T04:00:00Z").unwrap());
        assert_eq!(parse_resource_config_time(Some(&json!(""))), None);
        assert_eq!(parse_resource_config_time(Some(&json!(42))), None);
        assert_eq!(parse_iso_time_ms("not-a-date"), None);
        assert_eq!(parse_iso_time_ms("2026-02-30T00:00:00Z"), None);
    }

    #[core::prelude::v1::test]
    fn evaluates_version_system_and_window_rules() {
        let audience = ResourceConfigAudience {
            login: "logged_in".into(),
            user_level: Some(27.0),
            goods_version: Some(1.0),
            account_region: Some("cn".into()),
        };
        let ctx = ResourceConfigContext {
            client_version: "1.7.1".into(),
            system: "mac".into(),
            audience,
            now: parse_iso_time_ms("2026-06-16T12:00:00Z").unwrap(),
        };
        let mut base = ResourceConfigRules { min_version: Some("1.0.0".into()), systems: Some(vec!["mac".into(), "win".into()]), ..Default::default() };
        assert!(meets_resource_config_rules(&base, &ctx));
        base.max_version = Some("1.7.1".into());
        assert!(!meets_resource_config_rules(&base, &ctx));
        base.max_version = Some("not-a-version".into());
        assert!(!meets_resource_config_rules(&base, &ctx));
        let exact = ResourceConfigRules { exact_version: Some("1.7.1".into()), ..Default::default() };
        assert!(meets_resource_config_rules(&exact, &ctx));
        let win = ResourceConfigRules { systems: Some(vec!["win".into()]), ..Default::default() };
        assert!(!meets_resource_config_rules(&win, &ctx));
        let start = parse_resource_config_time(Some(&json!("2026-06-16T12:00:01Z")));
        let end = parse_resource_config_time(Some(&json!("2026-06-16T12:00:00Z")));
        assert!(is_within_window(start, None, ctx.now) == false);
        assert!(is_within_window(None, end, ctx.now) == true);
        let windowed = ResourceConfigRules { start_time: start, ..Default::default() };
        assert!(!meets_resource_config_rules(&windowed, &ctx));
    }

    #[core::prelude::v1::test]
    fn evaluates_parsers_and_display_frequency() {
        assert_eq!(non_empty_string(Some(&json!(""))), None);
        assert_eq!(non_empty_string(Some(&json!(" x "))), Some(" x ".into()));
        assert_eq!(trimmed_text(Some(&json!("  x  "))), Some("x".into()));
        assert_eq!(trimmed_text(Some(&json!("   "))), None);
        assert_eq!(parse_resource_config_systems(Some(&json!([" MAC ", 42, ""]))), Some(vec!["mac".into()]));
        assert_eq!(parse_resource_config_systems(Some(&json!([42]))), None);
        assert_eq!(parse_resource_config_display(Some(&json!("once"))), ResourceConfigDisplay::Once);
        assert_eq!(parse_resource_config_display(Some(&json!("24h"))), ResourceConfigDisplay::Always);
        assert_eq!(parse_resource_config_ttl_hours(Some(&json!(0))), 24.0);
        assert_eq!(parse_resource_config_ttl_hours(Some(&json!(72))), 72.0);

        let now = parse_iso_time_ms("2026-06-16T12:00:00.000Z").unwrap();
        assert!(should_display_resource_config_item("a", &rules(ResourceConfigDisplay::Always, None), &shown("a", "2026-06-16T11:59:59.000Z"), now));
        assert!(should_display_resource_config_item("once", &rules(ResourceConfigDisplay::Once, None), &ResourceConfigShownState::default(), now));
        assert!(!should_display_resource_config_item("once", &rules(ResourceConfigDisplay::Once, None), &shown("once", "2026-06-16T11:59:59.000Z"), now));
        assert!(should_display_resource_config_item("once", &rules(ResourceConfigDisplay::Once, None), &shown("once", "not-a-date"), now));
        assert!(!should_display_resource_config_item("c", &rules(ResourceConfigDisplay::Cooldown, Some(24.0)), &shown("c", "2026-06-16T00:00:00.000Z"), now));
        assert!(should_display_resource_config_item("c", &rules(ResourceConfigDisplay::Cooldown, Some(24.0)), &shown("c", "2026-06-15T12:00:00.000Z"), now));
        assert!(!should_display_resource_config_item("c", &rules(ResourceConfigDisplay::Cooldown, None), &shown("c", "2026-06-15T13:00:00.000Z"), now));
        assert!(!should_display_resource_config_item("c", &rules(ResourceConfigDisplay::Cooldown, Some(168.0)), &shown("c", "2026-06-09T12:00:01.000Z"), now));
    }
}
