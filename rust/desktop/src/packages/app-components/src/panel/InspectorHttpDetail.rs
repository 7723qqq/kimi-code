//! Port of `packages/app-components/src/panel/InspectorHttpDetail.vue` (385 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::step_timing::format_step_ms;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/panel/InspectorHttpDetail.vue";
pub const TS_LINES: usize = 385;

pub const TS_FUNCTIONS: &[&str] = &[
    "statusLabel",
    "statusVariant",
    "durationLabel",
    "sortedHeaders",
    "toJson",
    "phases",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HttpExchangeView {
    pub status: Option<i64>,
    pub status_text: Option<String>,
    pub failure: Option<String>,
    pub cancelled: bool,
    pub code: Option<i64>,
    pub sent_at: Option<f64>,
    pub ended_at: Option<f64>,
    pub queue_ms: Option<f64>,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhaseBar {
    pub key: &'static str,
    pub label: String,
    pub start_ms: f64,
    pub ms: f64,
    pub left_pct: f64,
    pub width_pct: f64,
}

pub fn is_pending(ex: &HttpExchangeView) -> bool {
    ex.ended_at.is_none()
}

pub fn is_code_failed(ex: &HttpExchangeView) -> bool {
    ex.code.is_some_and(|c| c != 0)
}

pub fn status_label(ex: &HttpExchangeView) -> String {
    if is_pending(ex) {
        return tr_en("panel.inspector.http.pending");
    }
    if ex.cancelled {
        return tr_en("panel.inspector.http.cancelled");
    }
    let Some(status) = ex.status else {
        return tr_en("panel.inspector.http.failed");
    };
    match ex.status_text.as_deref().filter(|s| !s.is_empty()) {
        Some(text) => format!("{status} {text}"),
        None => status.to_string(),
    }
}

pub fn status_variant(ex: &HttpExchangeView) -> &'static str {
    if is_pending(ex) || ex.cancelled {
        return "neutral";
    }
    if ex.failure.is_some() || ex.status.is_none() || ex.status.is_some_and(|s| s >= 500) {
        return "danger";
    }
    if ex.status.is_some_and(|s| s >= 400) {
        return "warning";
    }
    if ex.status.is_some_and(|s| s >= 300) {
        return "info";
    }
    "success"
}

pub fn request_ms(ex: &HttpExchangeView, now_ms: f64) -> f64 {
    if let Some(d) = ex.duration_ms {
        return d;
    }
    match ex.sent_at {
        Some(sent) => (now_ms - sent).max(0.0),
        None => 0.0,
    }
}

pub fn duration_label(ex: &HttpExchangeView, now_ms: f64) -> String {
    let queue_ms = ex.queue_ms.unwrap_or(0.0);
    let req_ms = request_ms(ex, now_ms);
    if is_pending(ex) {
        return tr_en("panel.inspector.http.elapsed").replace("{elapsed}", &format_step_ms(req_ms));
    }
    let total = format_step_ms(queue_ms + req_ms);
    if queue_ms == 0.0 {
        return total;
    }
    tr_en("panel.inspector.http.durationQueued")
        .replace("{total}", &total)
        .replace("{queue}", &format_step_ms(queue_ms))
}

pub fn inspector_http_detail_el(ex: &HttpExchangeView, now_ms: f64, th: Theme) -> Div {
    let status = status_label(ex);
    let duration = duration_label(ex, now_ms);
    let color = match status_variant(ex) {
        "danger" => th.danger,
        "warning" => th.warning,
        "info" => th.accent,
        "success" => th.success,
        _ => th.muted,
    };
    let mut card = div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().font_weight(FontWeight::MEDIUM).text_color(color).child(status))
                .child(div().text_size(px(11.)).text_color(th.faint).child(duration)),
        );
    if let Some(err) = ex.failure.as_deref().filter(|s| !s.is_empty()) {
        card = card.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    let bars = phases(ex, now_ms);
    if !bars.is_empty() {
        let mut timing = div().flex().flex_col().gap(px(3.)).pt(px(4.));
        for bar in bars {
            let bar_color = if bar.key == "queue" { th.warning } else { th.accent };
            let pct = bar.width_pct.clamp(2.0, 100.0) as f32 / 100.0;
            timing = timing.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(10.))
                    .child(div().w(px(56.)).flex_none().text_color(th.muted).child(bar.label))
                    .child(
                        div()
                            .flex_1()
                            .h(px(5.))
                            .rounded(px(3.))
                            .bg(th.surface)
                            .overflow_hidden()
                            .child(div().h_full().w(relative(pct)).bg(bar_color).rounded(px(3.))),
                    )
                    .child(div().flex_none().text_color(th.faint).child(format_step_ms(bar.ms))),
            );
        }
        card = card.child(timing);
    }
    card
}

pub fn sorted_headers(headers: Option<&serde_json::Map<String, Value>>) -> Vec<(String, String)> {
    let Some(map) = headers else {
        return Vec::new();
    };
    let mut pairs: Vec<(String, String)> = map
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
        .collect();
    pairs.sort_by(|(a, _), (b, _)| a.to_lowercase().cmp(&b.to_lowercase()));
    pairs
}

pub fn to_json(value: Option<&Value>) -> Option<String> {
    let v = value?;
    if v.is_null() {
        return None;
    }
    if let Some(s) = v.as_str() {
        Some(s.to_string())
    } else {
        serde_json::to_string_pretty(v).ok()
    }
}

pub fn phases(ex: &HttpExchangeView, now_ms: f64) -> Vec<PhaseBar> {
    let queue_ms = ex.queue_ms.unwrap_or(0.0);
    let req_ms = request_ms(ex, now_ms);
    let scale = (queue_ms + req_ms).max(1.0);
    let mut out = Vec::new();
    if ex.queue_ms.is_some() {
        out.push(PhaseBar {
            key: "queue",
            label: tr_en("panel.inspector.http.queue"),
            start_ms: 0.0,
            ms: queue_ms,
            left_pct: 0.0,
            width_pct: (queue_ms / scale) * 100.0,
        });
    }
    out.push(PhaseBar {
        key: "request",
        label: tr_en("panel.inspector.http.request"),
        start_ms: queue_ms,
        ms: req_ms,
        left_pct: (queue_ms / scale) * 100.0,
        width_pct: (req_ms / scale) * 100.0,
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_http_status_variants_headers_and_phase_bars() {
        let ex = HttpExchangeView {
            status: Some(404),
            status_text: Some("Not Found".into()),
            sent_at: Some(100.0),
            ended_at: Some(600.0),
            queue_ms: Some(100.0),
            duration_ms: Some(400.0),
            ..Default::default()
        };
        assert_eq!(status_label(&ex), "404 Not Found");
        assert_eq!(status_variant(&ex), "warning");
        assert_eq!(phases(&ex, 0.0).len(), 2);
        let mut h = serde_json::Map::new();
        h.insert("X-B".into(), Value::from("2"));
        h.insert("a".into(), Value::from("1"));
        let sorted = sorted_headers(Some(&h));
        assert_eq!(sorted[0].0, "a");
        assert_eq!(sorted[1].0, "X-B");
    }
}
