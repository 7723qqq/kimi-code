//! Port of `packages/app-components/src/panel/InspectorPane.vue` (515 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::{BTreeMap, BTreeSet};

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/panel/InspectorPane.vue";
pub const TS_LINES: usize = 515;

pub const TS_FUNCTIONS: &[&str] = &[
    "entryType",
    "isError",
    "distinct",
    "typeMode",
    "cycleType",
    "filtered",
    "heartbeat",
    "badgeClass",
    "badgeLabel",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const HEARTBEAT_STALE_MS: f64 = 20_000.0;
pub const DEFAULT_HIDDEN_TYPES: &[&str] = &["item.delta", "ping", "pong"];
pub const FOLLOW_BOTTOM_THRESHOLD_PX: f64 = 24.0;
pub const COPIED_RESET_MS: u64 = 1500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeFilterMode {
    Include,
    Exclude,
    None,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InspectorTraceEntry {
    pub id: String,
    pub source: String,
    pub kind: String,
    pub event_type: Option<String>,
    pub label: String,
    pub session_id: Option<String>,
    pub agent_id: Option<String>,
    pub request_id: Option<String>,
    pub code: Option<i64>,
    pub ts: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeartbeatStatus {
    pub age_seconds: u64,
    pub stale: bool,
    pub count: usize,
}

pub fn entry_type(e: &InspectorTraceEntry) -> &str {
    e.event_type.as_deref().unwrap_or(e.kind.as_str())
}

pub fn is_error(e: &InspectorTraceEntry) -> bool {
    let key_failure = e.kind == "client:key"
        && (e.label.ends_with(":error")
            || e.label.ends_with(":failed")
            || e.label.ends_with(":unhandled-rejection"));
    e.kind == "rest:error"
        || e.kind == "client:error"
        || e.code.is_some_and(|c| c != 0)
        || e.event_type.as_deref() == Some("error")
        || e.event_type.as_deref() == Some("parse-error")
        || key_failure
}

pub fn distinct(values: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    let mut set = BTreeSet::new();
    for value in values.into_iter().flatten() {
        if !value.is_empty() {
            set.insert(value);
        }
    }
    set.into_iter().collect()
}

pub fn default_type_mode(kind_or_event: &str) -> TypeFilterMode {
    if DEFAULT_HIDDEN_TYPES.contains(&kind_or_event) {
        TypeFilterMode::Exclude
    } else {
        TypeFilterMode::None
    }
}

pub fn type_mode(modes: &BTreeMap<String, TypeFilterMode>, kind_or_event: &str) -> TypeFilterMode {
    modes
        .get(kind_or_event)
        .copied()
        .unwrap_or_else(|| default_type_mode(kind_or_event))
}

pub fn cycle_type(modes: &mut BTreeMap<String, TypeFilterMode>, kind_or_event: &str) -> TypeFilterMode {
    let current = type_mode(modes, kind_or_event);
    let next = match current {
        TypeFilterMode::None => TypeFilterMode::Include,
        TypeFilterMode::Include => TypeFilterMode::Exclude,
        TypeFilterMode::Exclude => TypeFilterMode::None,
    };
    modes.insert(kind_or_event.to_string(), next);
    next
}

pub fn badge_class(e: &InspectorTraceEntry) -> &'static str {
    if is_error(e) {
        return "b-err";
    }
    if e.source == "rest" {
        return "b-rest";
    }
    if e.source == "client" {
        return "b-app";
    }
    if e.kind == "ws:lifecycle" {
        return "b-life";
    }
    if e.kind == "ws:out" {
        "b-out"
    } else {
        "b-in"
    }
}

pub fn inspector_pane_el(entries: &[InspectorTraceEntry], th: Theme) -> Div {
    let mut pane = div()
        .size_full()
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(8.));
    for entry in entries {
        let color = if is_error(entry) {
            th.danger
        } else if entry.source == "rest" {
            th.accent
        } else if entry.source == "client" {
            th.success
        } else {
            th.muted
        };
        let badge = badge_label(entry);
        let dir_glyph = if entry.kind == "ws:out" { "↗" } else { "↙" };
        pane = pane.child(
            div()
                .rounded(px(6.))
                .border_1()
                .border_color(if is_error(entry) { th.danger } else { th.line })
                .bg(th.surface)
                .px(px(8.))
                .py(px(4.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .child(
                    div()
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(4.))
                        .bg(th.sunken)
                        .text_size(px(10.))
                        .text_color(color)
                        .child(badge),
                )
                .child(div().flex_none().text_color(th.faint).child(dir_glyph))
                .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(color).child(entry_type(entry).to_string()))
                .child(div().flex_1().min_w_0().truncate().text_color(th.text).child(entry.label.clone())),
        );
    }
    pane
}

pub fn badge_label(e: &InspectorTraceEntry) -> &'static str {
    if e.source == "rest" {
        "REST"
    } else if e.source == "client" {
        "APP"
    } else {
        "WS"
    }
}

pub fn heartbeat(entries: &[InspectorTraceEntry], now_ms: f64, paused: bool) -> Option<HeartbeatStatus> {
    if paused {
        return None;
    }
    let pings: Vec<&InspectorTraceEntry> = entries
        .iter()
        .filter(|e| e.kind == "ws:in" && e.event_type.as_deref() == Some("ping"))
        .collect();
    let last = pings.last()?;
    let age_ms = (now_ms - last.ts).max(0.0);
    Some(HeartbeatStatus {
        age_seconds: (age_ms / 1000.0).floor() as u64,
        stale: age_ms > HEARTBEAT_STALE_MS,
        count: pings.len(),
    })
}

pub fn should_follow(scroll_height: f64, scroll_top: f64, client_height: f64) -> bool {
    scroll_height - scroll_top - client_height < FOLLOW_BOTTOM_THRESHOLD_PX
}

pub fn filter_entries<'a>(
    entries: &'a [InspectorTraceEntry],
    source_filter: &str,
    session_filter: &str,
    agent_filter: &str,
    text_filter: &str,
    errors_only: bool,
    type_modes: &BTreeMap<String, TypeFilterMode>,
) -> Vec<&'a InspectorTraceEntry> {
    let text = text_filter.trim().to_lowercase();
    let types: BTreeSet<&str> = entries.iter().map(entry_type).collect();
    let has_included = types.iter().any(|ty| type_mode(type_modes, ty) == TypeFilterMode::Include);
    entries
        .iter()
        .filter(|e| {
            if source_filter != "all" && e.source != source_filter {
                return false;
            }
            if !session_filter.is_empty() && e.session_id.as_deref() != Some(session_filter) {
                return false;
            }
            if !agent_filter.is_empty() && e.agent_id.as_deref() != Some(agent_filter) {
                return false;
            }
            if errors_only && !is_error(e) {
                return false;
            }
            let ty = entry_type(e);
            if type_mode(type_modes, ty) == TypeFilterMode::Exclude {
                return false;
            }
            if has_included && type_mode(type_modes, ty) != TypeFilterMode::Include {
                return false;
            }
            if !text.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    e.label,
                    e.kind,
                    e.event_type.as_deref().unwrap_or(""),
                    e.session_id.as_deref().unwrap_or(""),
                    e.agent_id.as_deref().unwrap_or(""),
                    e.request_id.as_deref().unwrap_or(""),
                )
                .to_lowercase();
                if !hay.contains(&text) {
                    return false;
                }
            }
            true
        })
        .collect()
}

pub fn filtered<'a>(events: &'a [InspectorTraceEntry], query: &str) -> Vec<&'a InspectorTraceEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return events.iter().collect();
    }
    events
        .iter()
        .filter(|e| {
            format!(
                "{} {} {} {} {}",
                e.kind,
                e.event_type.as_deref().unwrap_or(""),
                e.session_id.as_deref().unwrap_or(""),
                e.agent_id.as_deref().unwrap_or(""),
                e.request_id.as_deref().unwrap_or(""),
            )
            .to_ascii_lowercase()
            .contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn filters_entries_cycles_type_modes_and_computes_heartbeat() {
        let entries = vec![
            InspectorTraceEntry {
                id: "1".into(),
                source: "ws".into(),
                kind: "ws:in".into(),
                event_type: Some("ping".into()),
                label: "ping".into(),
                ts: 1_000.0,
                ..Default::default()
            },
            InspectorTraceEntry {
                id: "2".into(),
                source: "rest".into(),
                kind: "rest:error".into(),
                label: "GET /fail".into(),
                ts: 5_000.0,
                ..Default::default()
            },
        ];
        let mut modes = BTreeMap::new();
        assert_eq!(filter_entries(&entries, "all", "", "", "", false, &modes).len(), 1);
        assert_eq!(cycle_type(&mut modes, "ping"), TypeFilterMode::None);
        assert_eq!(filter_entries(&entries, "all", "", "", "", false, &modes).len(), 2);
        assert_eq!(badge_class(&entries[1]), "b-err");
        assert_eq!(badge_label(&entries[1]), "REST");
        let hb = heartbeat(&entries, 25_000.0, false).unwrap();
        assert_eq!(hb.age_seconds, 24);
        assert!(hb.stale);
    }
}

pub fn entry_snapshot(entry: &InspectorTraceEntry, raw_json: Option<&str>) -> String {
    let base = serde_json::json!({
        "id": entry.id,
        "source": entry.source,
        "kind": entry.kind,
        "eventType": entry.event_type,
        "label": entry.label,
        "ts": entry.ts,
    });
    match raw_json.and_then(|r| serde_json::from_str::<serde_json::Value>(r).ok()) {
        Some(raw) => serde_json::json!({
            "entry": base,
            "raw": raw,
        })
        .to_string(),
        None => base.to_string(),
    }
}

pub fn http_snapshot(entry: &InspectorTraceEntry, exchange: &serde_json::Value) -> (String, bool) {
    let pending = exchange.get("endedAt").is_none() || exchange.get("endedAt").is_some_and(serde_json::Value::is_null);
    let _ = entry;
    (exchange.to_string(), pending)
}

pub fn snapshot(
    entry: &InspectorTraceEntry,
    raw_json: Option<&str>,
    exchange: Option<&serde_json::Value>,
) -> (String, bool) {
    if entry.source == "rest" {
        if let Some(ex) = exchange {
            return http_snapshot(entry, ex);
        }
    }
    (entry_snapshot(entry, raw_json), false)
}

pub fn select_entry(selected_id: &mut Option<String>, entry_id: &str) -> bool {
    if selected_id.as_deref() == Some(entry_id) {
        *selected_id = None;
        false
    } else {
        *selected_id = Some(entry_id.to_string());
        true
    }
}

pub fn copy_selected(selected_json: Option<&str>, copy_ok: bool) -> bool {
    selected_json.is_some() && copy_ok
}

pub fn on_list_scroll(scroll_height: f64, scroll_top: f64, client_height: f64) -> bool {
    (scroll_height - scroll_top - client_height) < 24.0
}

pub fn clear_all(selected_id: &mut Option<String>, entries: &mut Vec<InspectorTraceEntry>) {
    entries.clear();
    *selected_id = None;
}
