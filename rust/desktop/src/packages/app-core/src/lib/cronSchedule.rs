//! Port of `packages/app-core/src/lib/cronSchedule.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::app_core::src::contracts::{translate, Translator};
use crate::prelude::*;
use serde_json::Map;

pub fn cron_field_int(s: &str, min: u64, max: u64) -> Option<u64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let v: u64 = s.parse().ok()?;
    if (min..=max).contains(&v) {
        Some(v)
    } else {
        None
    }
}

fn minute_step(field: &str) -> Option<u64> {
    let step = field.strip_prefix("*/")?;
    if step.is_empty() || !step.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    step.parse().ok()
}

fn pad2(value: u64) -> String {
    if value < 10 {
        format!("0{value}")
    } else {
        value.to_string()
    }
}

pub fn humanize_cron_schedule(
    t: &Translator<'_>,
    cron: &str,
    recurring: bool,
) -> Option<String> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let (min_f, hour_f, dom_f, month_f, dow_f) = (fields[0], fields[1], fields[2], fields[3], fields[4]);
    let hour_wild = hour_f == "*";
    let dom_wild = dom_f == "*";
    let month_wild = month_f == "*";
    let dow_wild = dow_f == "*";

    if !recurring && (dom_wild || month_wild || !dow_wild) {
        return None;
    }

    if hour_wild && dom_wild && month_wild && dow_wild {
        if min_f == "*" {
            return Some(translate(t, "tools.cron.schedule.everyMinute", &[]));
        }
        if let Some(step) = minute_step(min_f) {
            if step == 1 {
                return Some(translate(t, "tools.cron.schedule.everyMinute", &[]));
            }
            return if step > 1 && step <= 59 && 60 % step == 0 {
                Some(translate(
                    t,
                    "tools.cron.schedule.everyNMinutes",
                    &[("n", json!(step))],
                ))
            } else {
                None
            };
        }
        let minute = cron_field_int(min_f, 0, 59)?;
        return Some(translate(
            t,
            "tools.cron.schedule.hourlyAt",
            &[("minute", json!(minute))],
        ));
    }

    let minute = cron_field_int(min_f, 0, 59)?;
    let hour = cron_field_int(hour_f, 0, 23)?;
    let time = format!("{}:{}", pad2(hour), pad2(minute));

    if dom_wild && month_wild {
        if dow_wild {
            return Some(translate(
                t,
                "tools.cron.schedule.dailyAt",
                &[("time", json!(time))],
            ));
        }
        if dow_f == "1-5" {
            return Some(translate(
                t,
                "tools.cron.schedule.weekdaysAt",
                &[("time", json!(time))],
            ));
        }
        let dow = cron_field_int(dow_f, 0, 7)?;
        let day_key = format!("tools.cron.schedule.day.{}", if dow == 7 { 0 } else { dow });
        let day = t(&day_key, None);
        return Some(translate(
            t,
            "tools.cron.schedule.weeklyAt",
            &[("day", json!(day)), ("time", json!(time))],
        ));
    }

    if dow_wild {
        let dom = cron_field_int(dom_f, 1, 31)?;
        if month_wild {
            return Some(translate(
                t,
                "tools.cron.schedule.monthlyAt",
                &[("day", json!(dom)), ("time", json!(time))],
            ));
        }
        let month = cron_field_int(month_f, 1, 12)?;
        let month_key = format!("tools.cron.schedule.monthShort.{month}");
        let month_label = t(&month_key, None);
        let date = translate(
            t,
            "tools.cron.schedule.dateMD",
            &[("month", json!(month_label)), ("day", json!(dom))],
        );
        let key = if recurring {
            "tools.cron.schedule.yearlyAt"
        } else {
            "tools.cron.schedule.onceAt"
        };
        return Some(translate(
            t,
            key,
            &[("date", json!(date)), ("time", json!(time))],
        ));
    }

    None
}

pub fn cron_schedule_text(t: &Translator<'_>, cron: &str, recurring: bool) -> String {
    humanize_cron_schedule(t, cron, recurring).unwrap_or_else(|| cron.to_string())
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub fn locale_translator(locale: Locale) -> impl Fn(&str, Option<&Map<String, Value>>) -> String {
    move |key: &str, params: Option<&Map<String, Value>>| {
        let mut out = t(locale, key).to_string();
        if let Some(params) = params {
            for (name, value) in params {
                out = out.replace(&format!("{{{name}}}"), &value_text(value));
            }
        }
        out
    }
}

pub fn humanize_cron_schedule_for_locale(
    locale: Locale,
    cron: &str,
    recurring: bool,
) -> Option<String> {
    let t = locale_translator(locale);
    humanize_cron_schedule(&t, cron, recurring)
}

pub fn cron_schedule_text_for_locale(locale: Locale, cron: &str, recurring: bool) -> String {
    let t = locale_translator(locale);
    cron_schedule_text(&t, cron, recurring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn humanizes_all_fixed_patterns_in_en_and_zh() {
        let cases = [
            ("* * * * *", "Every minute", "每分钟"),
            ("*/5 * * * *", "Every 5 minutes", "每 5 分钟"),
            ("*/1 * * * *", "Every minute", "每分钟"),
            ("7 * * * *", "Hourly at minute 7", "每小时第 7 分钟"),
            ("30 9 * * *", "Daily at 09:30", "每天 09:30"),
            ("0 9 * * 1-5", "Weekdays at 09:00", "工作日 09:00"),
            ("0 9 * * 1", "Mondays at 09:00", "每周一 09:00"),
            ("0 9 * * 7", "Sundays at 09:00", "每周日 09:00"),
            ("0 9 15 * *", "Monthly on day 15 at 09:00", "每月 15 日 09:00"),
            ("49 18 19 9 *", "Yearly on Sep 19 at 18:49", "每年 9月19日 18:49"),
            ("0 0 1 1 *", "Yearly on Jan 1 at 00:00", "每年 1月1日 00:00"),
        ];
        for (cron, en, zh) in cases {
            assert_eq!(
                humanize_cron_schedule_for_locale(Locale::En, cron, true).as_deref(),
                Some(en),
                "en {cron}"
            );
            assert_eq!(
                humanize_cron_schedule_for_locale(Locale::Zh, cron, true).as_deref(),
                Some(zh),
                "zh {cron}"
            );
        }
    }

    #[core::prelude::v1::test]
    fn rejects_non_matching_patterns() {
        for cron in [
            "0 */2 * * *",
            "0 9 * * 1,3",
            "0 9 1-5 * *",
            "not a cron",
            "0 9 * *",
            "61 * * * *",
            "0 25 * * *",
            "*/40 * * * *",
            "*/7 * * * *",
        ] {
            assert!(humanize_cron_schedule_for_locale(Locale::En, cron, true).is_none(), "{cron}");
            assert!(humanize_cron_schedule_for_locale(Locale::Zh, cron, true).is_none(), "{cron}");
        }
    }

    #[core::prelude::v1::test]
    fn cron_schedule_text_falls_back_to_raw_expression() {
        assert_eq!(
            cron_schedule_text_for_locale(Locale::En, "*/5 * * * *", true),
            "Every 5 minutes"
        );
        assert_eq!(
            cron_schedule_text_for_locale(Locale::Zh, "*/5 * * * *", true),
            "每 5 分钟"
        );
        assert_eq!(
            cron_schedule_text_for_locale(Locale::En, "0 9 * * 1,3", true),
            "0 9 * * 1,3"
        );
    }

    #[core::prelude::v1::test]
    fn one_shot_only_humanizes_pinned_dates() {
        assert_eq!(
            humanize_cron_schedule_for_locale(Locale::En, "49 18 19 9 *", false).as_deref(),
            Some("Sep 19 at 18:49")
        );
        assert_eq!(
            humanize_cron_schedule_for_locale(Locale::Zh, "49 18 19 9 *", false).as_deref(),
            Some("9月19日 18:49")
        );
        for cron in ["0 9 * * *", "*/5 * * * *", "0 9 * * 1", "0 9 15 * *"] {
            assert!(humanize_cron_schedule_for_locale(Locale::En, cron, false).is_none());
            assert!(humanize_cron_schedule_for_locale(Locale::Zh, cron, false).is_none());
        }
    }

    #[core::prelude::v1::test]
    fn translator_receives_named_params() {
        let t = |key: &str, params: Option<&Map<String, Value>>| {
            let mut out = key.to_string();
            if let Some(params) = params {
                if let Some(n) = params.get("n") {
                    out.push_str(&format!("={n}"));
                }
            }
            out
        };
        assert_eq!(
            humanize_cron_schedule(&t, "*/10 * * * *", true).as_deref(),
            Some("tools.cron.schedule.everyNMinutes=10")
        );
    }
}
