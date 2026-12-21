//! Port of `packages/app-core/src/lib/cacheHint.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn valid_cache_hint_config(raw: &Value) -> bool {
    if raw.get("version").and_then(Value::as_i64) != Some(1) {
        return false;
    }
    let Some(map) = raw.get("config").and_then(Value::as_object) else {
        return false;
    };
    map.values().all(|r| {
        r.get("min_tokens_to_hint").and_then(Value::as_f64).is_some()
            && r.get("cache_duration").and_then(Value::as_f64).is_some()
    })
}
