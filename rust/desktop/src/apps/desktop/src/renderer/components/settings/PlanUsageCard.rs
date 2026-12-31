//! Plan usage card (renderer/settings/PlanUsageCard.vue).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::plan_usage::{
    formatQuotaLabel, formatResetAt, monthlyBreakdown, quotaUsageRows, usagePercent, usageSeverity,
    QuotaUsageKey,
};
use serde_json::Map;

impl Desktop {
    pub fn load<T>(&mut self, fetch: impl FnOnce() -> T) -> T {
        fetch()
    }

    pub fn money(cents: f64, currency: &str) -> String {
        let (symbol, number) = crate::packages::app_core::src::lib::plan_usage::moneyParts(cents, currency);
        format!("{symbol}{number}")
    }

    pub fn reset_hint(reset_at: Option<&str>, locale: Locale) -> String {
        let Some(reset_at) = reset_at else {
            return String::new();
        };
        let tr = Self::plan_usage_translator(locale);
        formatResetAt(reset_at, &tr)
    }

    fn plan_usage_translator(locale: Locale) -> impl Fn(&str, Option<&Map<String, Value>>) -> String {
        move |key: &str, params: Option<&Map<String, Value>>| -> String {
            let mut out = t(locale, key).to_string();
            if let Some(params) = params {
                for (name, value) in params {
                    let rendered = value
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| value.to_string());
                    out = out.replace(&format!("{{{name}}}"), &rendered);
                }
            }
            out
        }
    }

    fn plan_usage_severity_color(th: Theme, severity: &str) -> Hsla {
        match severity {
            "danger" => th.danger,
            "warn" => th.warning,
            _ => th.accent,
        }
    }

    pub fn plan_upgrade_card_el(&self, th: Theme, global: bool, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale();
        let upgrade_url = if global {
            "https://www.kimi.ai/code?from=kimi_code_desktop"
        } else {
            "https://www.kimi.com/code?from=kimi_code_desktop"
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .border(px(1.))
            .border_color(th.line)
            .bg(th.sidebar_bg)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(th.text)
                            .child(t(locale, "settings.planUsage.freeTitle")),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(t(locale, "settings.planUsage.freeHint")),
                    ),
            )
            .child(
                div()
                    .id("account-plan-upgrade")
                    .flex_none()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .border(px(1.))
                    .border_color(th.line)
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(t(locale, "login.upgradeNow"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_this, _ev, _w, cx| {
                            open_url(upgrade_url);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element()
    }

    pub fn plan_usage_card_el(
        &self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let usage = data.get("usage")?;
        if usage.is_null() {
            return None;
        }
        let quota = usage.get("quota").unwrap_or(usage);
        let locale = self.locale();
        let tr = Self::plan_usage_translator(locale);
        let rows = quotaUsageRows(quota);
        let breakdown = monthlyBreakdown(quota);
        let mut col = div().flex().flex_col().gap(px(8.));
        col = col.child(
            div()
                .text_size(px(13.))
                .text_color(th.text)
                .child(t(locale, "settings.planUsage.title")),
        );
        if rows.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(locale, "settings.planUsage.empty")),
            );
        }
        for row in &rows {
            let ratio = row
                .entry
                .get("usedRatio")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let pct = usagePercent(ratio);
            let sev = usageSeverity(ratio);
            let color = Self::plan_usage_severity_color(th, sev);
            let label = formatQuotaLabel(row.key, &tr);
            let reset_text = row
                .entry
                .get("resetAt")
                .and_then(Value::as_str)
                .map(|reset_at| formatResetAt(reset_at, &tr))
                .unwrap_or_default();
            let mut main = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(label),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(th.text)
                                .child(
                                    tr("settings.planUsage.usedPct", Some(&{
                                        let mut m = Map::new();
                                        m.insert("pct".into(), json!(pct));
                                        m
                                    })),
                                ),
                        ),
                );
            if !reset_text.is_empty() {
                main = main.child(
                    div()
                        .text_size(px(11.))
                        .text_color(th.faint)
                        .child(reset_text),
                );
            }
            if row.key == QuotaUsageKey::MonthTotal {
                if let Some(ref b) = breakdown {
                    let code_pct = (b.codeRatio.clamp(0.0, 1.0) * 100.0).round() as i64;
                    let name_code = tr("settings.planUsage.segmentUsage", Some(&{
                        let mut m = Map::new();
                        m.insert("name".into(), json!("Code"));
                        m.insert("pct".into(), json!(code_pct));
                        m
                    }));
                    let kimi_pct = (b.kimiRatio.clamp(0.0, 1.0) * 100.0).round() as i64;
                    let name_kimi = tr("settings.planUsage.segmentUsage", Some(&{
                        let mut m = Map::new();
                        m.insert("name".into(), json!("Kimi"));
                        m.insert("pct".into(), json!(kimi_pct));
                        m
                    }));
                    main = main.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(11.))
                            .text_color(th.faint)
                            .child(name_kimi)
                            .child(name_code),
                    );
                }
            }
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(main)
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(th.sunken)
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(relative(ratio.clamp(0.0, 1.0) as f32))
                                    .bg(color),
                            ),
                    ),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(col)
                .into_any_element(),
        )
    }
}