//! Port of `packages/product/src/resource-configs/node/shown-state.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::super::common::rules::{parse_iso_time_ms, ResourceConfigShownRecord, ResourceConfigShownState};
use crate::packages::product::src::shared::node::json_file::{read_json_file, write_json_file};

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/node/shown-state.ts";
pub const TS_LINES: usize = 59;

pub fn empty_resource_config_shown_state() -> ResourceConfigShownState {
    ResourceConfigShownState::default()
}

pub fn resource_config_shown_state_file(name: &str, client: &str, cache_dir: &Path) -> PathBuf {
    cache_dir.join("resource-configs").join(client).join(format!("{name}.json"))
}

pub fn parse_resource_config_shown_state(value: &Value) -> Option<ResourceConfigShownState> {
    let obj = value.as_object()?;
    for key in obj.keys() {
        if key != "version" && key != "shown" {
            return None;
        }
    }
    let version = obj.get("version")?;
    if !version.is_number() || version.as_f64() != Some(1.0) {
        return None;
    }
    let normalized_shown = match obj.get("shown").and_then(Value::as_object) {
        Some(shown_map) => {
            let mut normalized = Map::new();
            for (id, record) in shown_map {
                if id.is_empty() {
                    continue;
                }
                let Some(record_obj) = record.as_object() else { continue };
                let Some(last_shown_at) = record_obj.get("lastShownAt").and_then(Value::as_str) else { continue };
                if parse_iso_time_ms(last_shown_at).is_none() {
                    continue;
                }
                normalized.insert(id.clone(), json!({ "lastShownAt": last_shown_at }));
            }
            normalized
        }
        None => Map::new(),
    };
    let mut shown: BTreeMap<String, ResourceConfigShownRecord> = BTreeMap::new();
    for (id, record) in &normalized_shown {
        let last_shown_at = record.get("lastShownAt").and_then(Value::as_str)?;
        if last_shown_at.is_empty() || parse_iso_time_ms(last_shown_at).is_none() {
            return None;
        }
        shown.insert(id.clone(), ResourceConfigShownRecord { last_shown_at: last_shown_at.to_string() });
    }
    Some(ResourceConfigShownState { version: 1, shown })
}

pub fn read_resource_config_shown_state(file: &Path) -> ResourceConfigShownState {
    match read_json_file(file) {
        Ok(Some(value)) => parse_resource_config_shown_state(&value).unwrap_or_else(empty_resource_config_shown_state),
        _ => empty_resource_config_shown_state(),
    }
}

pub fn resource_config_shown_state_to_value(state: &ResourceConfigShownState) -> Value {
    let mut shown = Map::new();
    for (id, record) in &state.shown {
        shown.insert(id.clone(), json!({ "lastShownAt": record.last_shown_at }));
    }
    json!({ "version": state.version, "shown": Value::Object(shown) })
}

pub fn write_resource_config_shown_state(
    file: &Path,
    state: &ResourceConfigShownState,
) -> Result<(), String> {
    write_json_file(file, &resource_config_shown_state_to_value(state)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let suffix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("kimi-resource-configs-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[core::prelude::v1::test]
    fn path_and_empty_and_corrupt_and_version() {
        let dir = temp_dir("shown");
        let file = resource_config_shown_state_file("example_config", "desktop", &dir);
        assert_eq!(file, dir.join("resource-configs").join("desktop").join("example_config.json"));
        assert_eq!(read_resource_config_shown_state(&file), empty_resource_config_shown_state());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{\"broken\"").unwrap();
        assert_eq!(read_resource_config_shown_state(&file), empty_resource_config_shown_state());
        std::fs::write(&file, r#"{"version":2,"shown":{}}"#).unwrap();
        assert_eq!(read_resource_config_shown_state(&file), empty_resource_config_shown_state());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[core::prelude::v1::test]
    fn writes_reads_and_drops_invalid_records() {
        let dir = temp_dir("records");
        let file = resource_config_shown_state_file("example_config", "desktop", &dir);
        let mut shown = BTreeMap::new();
        shown.insert("active".to_string(), ResourceConfigShownRecord { last_shown_at: "2026-06-16T00:00:00.000Z".into() });
        let state = ResourceConfigShownState { version: 1, shown };
        write_resource_config_shown_state(&file, &state).unwrap();
        assert_eq!(read_resource_config_shown_state(&file), state);

        let raw = json!({
            "version": 1,
            "shown": {
                "valid": { "lastShownAt": "2026-06-16T00:00:00.000Z" },
                "invalid": { "lastShownAt": "not-a-date" },
                "malformed": { "shownAt": "2026-06-16T00:00:00.000Z" }
            }
        });
        let parsed = parse_resource_config_shown_state(&raw).unwrap();
        assert_eq!(parsed.shown.len(), 1);
        assert_eq!(parsed.shown.get("valid").unwrap().last_shown_at, "2026-06-16T00:00:00.000Z");

        // Preprocess normalizes a missing/non-object `shown` to an empty object.
        let normalized = parse_resource_config_shown_state(&json!({ "version": 1, "shown": null })).unwrap();
        assert!(normalized.shown.is_empty());
        assert!(parse_resource_config_shown_state(&json!({ "version": 1, "shown": {}, "extra": true })).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
