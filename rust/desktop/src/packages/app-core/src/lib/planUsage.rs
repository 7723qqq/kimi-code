//! Port of packages/app-core/src/lib/planUsage.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{Map, Value};
use std::time::{SystemTime, UNIX_EPOCH};

pub type UsageTranslator<'a> = dyn Fn(&str, Option<&Map<String, Value>>) -> String + 'a;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaUsageKey {
    Limit5h,
    Limit7d,
    MonthTotal,
}

impl QuotaUsageKey {
    pub fn as_str(self) -> &'static str {
        match self {
            QuotaUsageKey::Limit5h => "limit5h",
            QuotaUsageKey::Limit7d => "limit7d",
            QuotaUsageKey::MonthTotal => "monthTotal",
        }
    }
}

#[derive(Clone, Debug)]
pub struct QuotaUsageRow {
    pub key: QuotaUsageKey,
    pub entry: Value,
}

pub fn quotaUsageRows(quota: &Value) -> Vec<QuotaUsageRow> {
    let mut rows = Vec::new();
    let Some(usages) = quota.get("usages") else {
        return rows;
    };
    for key in [
        QuotaUsageKey::Limit5h,
        QuotaUsageKey::Limit7d,
        QuotaUsageKey::MonthTotal,
    ] {
        if let Some(entry) = usages.get(key.as_str()).filter(|v| !v.is_null()) {
            rows.push(QuotaUsageRow {
                key,
                entry: entry.clone(),
            });
        }
    }
    rows
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonthlyBreakdown {
    pub totalRatio: f64,
    pub codeRatio: f64,
    pub kimiRatio: f64,
}

pub fn monthlyBreakdown(quota: &Value) -> Option<MonthlyBreakdown> {
    let usages = quota.get("usages")?;
    let total = usages.get("monthTotal").filter(|v| !v.is_null())?;
    let total_ratio = total.get("usedRatio").and_then(Value::as_f64).unwrap_or(0.0);
    let raw_code = usages
        .get("monthCode")
        .and_then(|v| v.get("usedRatio"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let code_ratio = clampRatio(raw_code);
    let kimi_ratio = clampRatio(((total_ratio - code_ratio) * 1e6).round() / 1e6);
    Some(MonthlyBreakdown {
        totalRatio: total_ratio,
        codeRatio: code_ratio,
        kimiRatio: kimi_ratio,
    })
}

fn params1(n: i64) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("n".to_string(), Value::from(n));
    map
}

pub fn formatQuotaLabel(key: QuotaUsageKey, t: &UsageTranslator<'_>) -> String {
    match key {
        QuotaUsageKey::Limit5h => t("settings.planUsage.hourLimit", Some(&params1(5))),
        QuotaUsageKey::Limit7d => t("settings.planUsage.weekLimit", Some(&params1(1))),
        QuotaUsageKey::MonthTotal => t("settings.planUsage.monthlyLimit", None),
    }
}

fn parse_iso_ms(iso: &str) -> Option<f64> {
    let secs = super::parse_iso_secs(iso)?;
    let frac = iso
        .get(19..)
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                None
            } else {
                digits
                    .parse::<f64>()
                    .ok()
                    .map(|v| v / 10f64.powi(digits.len() as i32))
            }
        })
        .unwrap_or(0.0);
    Some(secs as f64 * 1000.0 + frac * 1000.0)
}

pub fn formatResetAt(resetAt: &str, t: &UsageTranslator<'_>) -> String {
    let Some(reset_ms) = parse_iso_ms(resetAt) else {
        return String::new();
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    let total_seconds = ((reset_ms - now_ms) / 1000.0).floor() as i64;
    if total_seconds <= 0 {
        return t("settings.planUsage.resetDone", None);
    }
    let days = total_seconds / 86400;
    let hours = (total_seconds % 86400) / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let mut parts: Vec<String> = Vec::new();
    if days > 0 {
        parts.push(t("settings.planUsage.durationDay", Some(&params1(days))));
        parts.push(t("settings.planUsage.durationHour", Some(&params1(hours))));
        parts.push(t("settings.planUsage.durationMinute", Some(&params1(minutes))));
    } else if hours > 0 {
        parts.push(t("settings.planUsage.durationHour", Some(&params1(hours))));
        parts.push(t("settings.planUsage.durationMinute", Some(&params1(minutes))));
    } else if minutes > 0 {
        parts.push(t("settings.planUsage.durationMinute", Some(&params1(minutes))));
    } else {
        parts.push(t("settings.planUsage.durationSecond", Some(&params1(total_seconds))));
    }
    let mut params = Map::new();
    params.insert("duration".to_string(), Value::String(parts.join(" ")));
    t("settings.planUsage.resetsIn", Some(&params))
}

pub fn clampRatio(ratio: f64) -> f64 {
    if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub fn usageSeverity(ratio: f64) -> &'static str {
    let r = clampRatio(ratio);
    if r >= 0.85 {
        "danger"
    } else if r >= 0.5 {
        "warn"
    } else {
        "ok"
    }
}

pub fn usagePercent(ratio: f64) -> i64 {
    (clampRatio(ratio) * 100.0).round() as i64
}

pub const MAX_USER_LEVEL: i64 = 30;
pub const FREE_USER_LEVEL: i64 = 10;
pub const FREE_USER_LEVEL_V2: i64 = 15;

pub fn shouldShowUpgrade(userLevel: Option<i64>) -> bool {
    matches!(userLevel, Some(level) if level < MAX_USER_LEVEL)
}

pub fn isFreePlan(userLevel: i64, goodsVersion: Option<i64>) -> bool {
    userLevel <= if goodsVersion == Some(2) { FREE_USER_LEVEL_V2 } else { FREE_USER_LEVEL }
}

pub fn moneyParts(cents: f64, currency: &str) -> (String, String) {
    let formatted = format!("{:.2}", cents / 100.0);
    match currency.to_uppercase().as_str() {
        "CNY" => ("¥".to_string(), formatted),
        "USD" => ("$".to_string(), formatted),
        _ => (String::new(), format!("{formatted} {currency}")),
    }
}


pub fn extractQuotaResetPercent(cardName: &str) -> Option<String> {
    let chars: Vec<char> = cardName.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit() {
            let start = index;
            while index < chars.len() && chars[index].is_ascii_digit() {
                index += 1;
            }
            if index < chars.len() && chars[index] == '.' {
                let mut probe = index + 1;
                while probe < chars.len() && chars[probe].is_ascii_digit() {
                    probe += 1;
                }
                if probe > index + 1 {
                    index = probe;
                }
            }
            if index < chars.len() && chars[index] == '%' {
                return Some(chars[start..=index].iter().collect());
            }
        } else {
            index += 1;
        }
    }
    None
}

pub fn formatQuotaResetCardRowTitle(cardName: &str, t: &UsageTranslator<'_>) -> String {
    let trimmed = cardName.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else {
        t("settings.quotaReset.defaultCardName", None)
    }
}

pub fn formatQuotaResetTimestamp(iso: &str) -> String {
    let Some(ms) = parse_iso_ms(iso) else {
        return String::new();
    };
    let secs = (ms / 1000.0).floor() as i64;
    let (year, month, day, hour, minute) = super::local_civil_from_unix_secs(secs);
    format!("{year:04}/{month:02}/{day:02} {hour:02}:{minute:02}")
}

pub fn quotaResetApiLanguage(locale: &str) -> String {
    if locale.trim().to_lowercase().starts_with("zh") {
        "zh-CN".to_string()
    } else {
        "en-US".to_string()
    }
}

pub fn isQuotaResetBusinessErrorCode(code: Option<&str>) -> bool {
    code.is_some_and(|value| value.starts_with("REASON_QUOTA_RESET_"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn quota_helpers_and_money() {
        let quota = json!({
            "usages": {
                "limit5h": {"usedRatio": 0.5},
                "monthTotal": {"usedRatio": 0.7},
                "monthCode": {"usedRatio": 0.3}
            }
        });
        let rows = quotaUsageRows(&quota);
        assert_eq!(rows.len(), 2);
        let mb = monthlyBreakdown(&quota).unwrap();
        assert!((mb.kimiRatio - 0.4).abs() < 1e-9);
        assert_eq!(usageSeverity(0.85), "danger");
        assert_eq!(usageSeverity(0.5), "warn");
        assert_eq!(usagePercent(0.456), 46);
        assert_eq!(moneyParts(12345.0, "USD"), ("$".to_string(), "123.45".to_string()));
        assert_eq!(moneyParts(100.0, "EUR"), (String::new(), "1.00 EUR".to_string()));
        assert!(shouldShowUpgrade(Some(29)));
        assert!(!shouldShowUpgrade(Some(30)));
        assert!(isFreePlan(15, Some(2)));
        assert!(!isFreePlan(15, None));
    }
}