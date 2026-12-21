//! Port of `packages/app-core/src/lib/effortSwitch.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn normalize_effort_descs(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({ "enable": false, "items": {} });
    }
    let mut items = json!({});
    if let Some(map) = raw
        .get("descriptions")
        .and_then(|d| d.get("items"))
        .and_then(Value::as_object)
    {
        for (effort, value) in map {
            if let Some(loc) = value.as_object().and_then(|_| norm_localized(value)) {
                items.as_object_mut().unwrap().insert(effort.clone(), loc);
            }
        }
    }
    let enable = raw
        .get("descriptions")
        .and_then(|d| d.get("enable"))
        .and_then(Value::as_bool)
        == Some(true);
    json!({ "enable": enable, "items": items })
}
