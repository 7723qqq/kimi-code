//! Ported from apps/desktop/src/main/lib/cron.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;


pub fn humanize_cron_schedule(cron: &str, recurring: bool) -> Option<String> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let (min_f, hour_f, dom_f, month_f, dow_f) = (fields[0], fields[1], fields[2], fields[3], fields[4]);
    let (hour_wild, dom_wild, month_wild, dow_wild) = (hour_f == "*", dom_f == "*", month_f == "*", dow_f == "*");
    if !recurring && (dom_wild || month_wild || !dow_wild) {
        return None;
    }
    if hour_wild && dom_wild && month_wild && dow_wild {
        if min_f == "*" {
            return Some(tr_fmt(initial_locale(), "每分钟", &[]));
        }
        if let Some(step) = min_f.strip_prefix("*/") {
            let n: u64 = step.parse().ok()?;
            if n == 1 {
                return Some(tr_fmt(initial_locale(), "每分钟", &[]));
            }
            return if n > 1 && n <= 59 && 60 % n == 0 {
                Some(tr_fmt_named(initial_locale(), "每 {n} 分钟", &[("n", (n).to_string())]))
            } else {
                None
            };
        }
        let minute = cron_field_int(min_f, 0, 59)?;
        return Some(tr_fmt_named(initial_locale(), "每小时第 {minute} 分钟", &[("minute", (minute).to_string())]));
    }
    let minute = cron_field_int(min_f, 0, 59)?;
    let hour = cron_field_int(hour_f, 0, 23)?;
    let time = format!("{hour:02}:{minute:02}");
    if dom_wild && month_wild {
        if dow_wild {
            return Some(tr_fmt_named(initial_locale(), "每天 {time}", &[("time", (time).to_string())]));
        }
        if dow_f == "1-5" {
            return Some(tr_fmt_named(initial_locale(), "工作日 {time}", &[("time", (time).to_string())]));
        }
        let dow = cron_field_int(dow_f, 0, 7)?;
        let dow_idx = (if dow == 7 { 0 } else { dow }) as usize;
        let day_name = match initial_locale() {
            Locale::En => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][dow_idx],
            Locale::Zh => ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][dow_idx],
        };
        return Some(tr_fmt_named(initial_locale(), "每{day_name} {time}", &[("day_name", (day_name).to_string()), ("time", (time).to_string())]));
    }
    if dow_wild {
        let dom = cron_field_int(dom_f, 1, 31)?;
        if month_wild {
            return Some(tr_fmt_named(initial_locale(), "每月 {dom} 日 {time}", &[("dom", (dom).to_string()), ("time", (time).to_string())]));
        }
        let month = cron_field_int(month_f, 1, 12)?;
        let date = tr_fmt_named(initial_locale(), "{month}月{dom}日", &[("month", (month).to_string()), ("dom", (dom).to_string())]);
        return Some(if recurring {
            tr_fmt_named(initial_locale(), "每年 {date} {time}", &[("date", (date).to_string()), ("time", (time).to_string())])
        } else {
            format!("{date} {time}")
        });
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollapsedPrompt {
    pub text: String,
    pub has_more: bool,
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn take_utf16_prefix(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = ch.len_utf16();
        if used + width > limit {
            break;
        }
        out.push(ch);
        used += width;
    }
    out
}

pub fn collapse_prompt(text: &str, limit: usize) -> CollapsedPrompt {
    let first_line = text.split('\n').next().unwrap_or("");
    let has_more = text.contains('\n') || utf16_len(text) > limit;
    let collapsed = if utf16_len(first_line) > limit {
        format!("{}…", take_utf16_prefix(first_line, limit).trim_end())
    } else {
        first_line.to_string()
    };
    CollapsedPrompt {
        text: collapsed,
        has_more,
    }
}

pub fn collapse_prompt_default(text: &str) -> CollapsedPrompt {
    collapse_prompt(text, 120)
}

pub fn structured_rows(value: &Value) -> String {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| {
                let rendered = match v {
                    Value::String(s) => truncate(s, 120),
                    Value::Array(arr) => tr_fmt(initial_locale(), "[{} 项]", &[(arr.len()).to_string()]),
                    Value::Object(inner) => tr_fmt(initial_locale(), "{{{} 项}}", &[(inner.len()).to_string()]),
                    Value::Null => "—".to_string(),
                    other => other.to_string(),
                };
                format!("{k}: {rendered}")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::String(s) => truncate(s, 2000),
        Value::Array(arr) => tr_fmt(initial_locale(), "[{} 项]", &[(arr.len()).to_string()]),
        Value::Null => String::new(),
        other => truncate(&other.to_string(), 200),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn keeps_short_single_line_prompt_intact() {
        let result = collapse_prompt_default("Check the deploy status");
        assert_eq!(result.text, "Check the deploy status");
        assert!(!result.has_more);
    }

    #[core::prelude::v1::test]
    fn truncates_long_prompt_with_ellipsis() {
        let long = "a".repeat(150);
        let result = collapse_prompt(&long, 120);
        assert!(result.has_more);
        assert!(result.text.ends_with('…'));
        assert!(result.text.len() < long.len());
    }

    #[core::prelude::v1::test]
    fn shows_only_first_line_for_multiline_prompt() {
        let result = collapse_prompt_default("first line\nsecond line\nthird line");
        assert_eq!(result.text, "first line");
        assert!(result.has_more);
    }
}
