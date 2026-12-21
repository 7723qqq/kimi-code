//! Ported from apps/desktop/src/main/diagnostics/incidents.ts (77 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MAX_INCIDENT_CHARS: usize = 512 * 1024;

/// incidents.ts: incidentFileName — ISO stamp with `:`/`.` replaced by `-`,
/// then `-<kind>-<pid>.json`.
pub fn incident_file_name(kind: &str, secs: i64, millis: u32, pid: u32) -> String {
    let (year, month, day, hour, minute) = local_civil_from_unix_secs(secs);
    let second = secs.rem_euclid(60) as u32;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z-{kind}-{pid}.json"
    )
    .replace([':', '.'], "-")
}

/// incidents.ts: serializeIncident — pretty JSON, halving `recentLog` until the
/// payload fits MAX_INCIDENT_CHARS.
pub fn serialize_incident(incident: &Value, recent_log: &[String]) -> String {
    let mut log: Vec<String> = recent_log.to_vec();
    loop {
        let mut copy = incident.clone();
        if let Some(obj) = copy.as_object_mut() {
            obj.insert("recentLog".into(), json!(log));
        }
        let text = serde_json::to_string_pretty(&copy).unwrap_or_default();
        if text.len() <= MAX_INCIDENT_CHARS || log.is_empty() {
            return text;
        }
        let keep = log.len() - (log.len() + 1) / 2;
        log = log.split_off(keep);
    }
}

pub fn incidents_self_checks() -> Result<(), String> {
    let name = incident_file_name("white-screen", 0, 250, 4242);
    if !name.ends_with("-white-screen-4242.json") || name.contains(':') || name.contains('.') {
        return Err(format!("incident_file_name: {name}"));
    }
    if name.len() != "1970-01-01T00-00-00-250Z-white-screen-4242.json".len() {
        return Err(format!("incident_file_name length: {name}"));
    }
    let incident = json!({"kind": "white-screen", "summary": "s"});
    let text = serialize_incident(&incident, &["a".into(), "b".into()]);
    let parsed: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if parsed.get("recentLog").and_then(|v| v.as_array()).map(|a| a.len()) != Some(2) {
        return Err("recent log preserved".into());
    }
    let big: Vec<String> = (0..20_000).map(|i| format!("line-{i}-{}", "x".repeat(64))).collect();
    let trimmed = serialize_incident(&incident, &big);
    if trimmed.len() > MAX_INCIDENT_CHARS {
        return Err(format!("serialize did not trim: {}", trimmed.len()));
    }
    let parsed: Value = serde_json::from_str(&trimmed).map_err(|e| e.to_string())?;
    let kept = parsed.get("recentLog").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
    if kept == 0 || kept >= big.len() {
        return Err(format!("recent log trim: {kept}"));
    }
    Ok(())
}
