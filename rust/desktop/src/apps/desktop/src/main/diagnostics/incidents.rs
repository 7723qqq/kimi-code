//! Ported from apps/desktop/src/main/diagnostics/incidents.ts (77 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MAX_INCIDENT_CHARS: usize = 512 * 1024;

/// incidents.ts: incidentFileName — ISO stamp with `:`/`.` replaced by `-`,
/// then `-<kind>-<pid>.json`.
pub fn incident_file_name(kind: &str, secs: i64, millis: u32, pid: u32) -> String {
    let (year, month, day) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86_400);
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let second = tod % 60;
    let stamp = format!("{year:04}-{month:02}-{day:02}T{hour:02}-{minute:02}-{second:02}-{millis:03}Z");
    format!("{stamp}-{kind}-{pid}.json")
}

pub fn write_incident(
    dir: &std::path::Path,
    kind: &str,
    incident: &Value,
    recent_log: &[String],
) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create incident dir: {e}"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let path = dir.join(incident_file_name(
        kind,
        now.as_secs() as i64,
        now.subsec_millis(),
        std::process::id(),
    ));
    let body = serialize_incident(incident, recent_log);
    let value: Value = serde_json::from_str(&body).map_err(|error| format!("serialize incident: {error}"))?;
    crate::app::atomic_json::write_atomic_json_sync(&path, &value).map_err(|error| format!("write incident: {error}"))?;
    Ok(path)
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
        let discard = (log.len() + 1) / 2;
        log = log.split_off(discard);
    }
}

pub fn incidents_self_checks() -> Result<(), String> {
    let name = incident_file_name("white-screen", 0, 250, 4242);
    if !name.ends_with("-white-screen-4242.json") || name.contains(':') || name.trim_end_matches(".json").contains('.') {
        return Err(format!("incident_file_name: {name}"));
    }
    if name != "1970-01-01T00-00-00-250Z-white-screen-4242.json" {
        return Err(format!("incident_file_name UTC mismatch: {name}"));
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
    let one = serialize_incident(&incident, &["x".repeat(MAX_INCIDENT_CHARS + 1)]);
    let parsed: Value = serde_json::from_str(&one).map_err(|error| error.to_string())?;
    if parsed["recentLog"].as_array().is_none_or(|log| !log.is_empty()) { return Err("Oversized single log entry must be removed".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn native_incidents_keep_json_extension_and_remove_oversized_single_log() {
        assert_eq!(incident_file_name("native", 0, 0, 42), "1970-01-01T00-00-00-000Z-native-42.json");
        let text = serialize_incident(&serde_json::json!({"kind":"native"}), &["x".repeat(MAX_INCIDENT_CHARS + 1)]);
        let incident: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(incident["recentLog"], serde_json::json!([]));
        assert!(text.len() < MAX_INCIDENT_CHARS);
    }
}

pub fn page_evidence(page: Option<Value>, screenshot: Option<Value>) -> Value {
    match (page, screenshot) {
        (Some(page), Some(screenshot)) => serde_json::json!({ "page": page, "screenshot": screenshot }),
        _ => serde_json::json!({}),
    }
}
