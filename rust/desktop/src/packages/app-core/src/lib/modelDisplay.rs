//! Port of `packages/app-core/src/lib/modelDisplay.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn norm_localized(raw: &Value) -> Option<Value> {
    if !raw.is_object() {
        return None;
    }
    let en = raw.get("en");
    let zh = raw.get("zh");
    if en.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    if zh.map(|v| !v.is_string()).unwrap_or(false) {
        return None;
    }
    let mut out = json!({});
    if let Some(v) = en.and_then(Value::as_str) {
        out["en"] = Value::String(v.to_string());
    }
    if let Some(v) = zh.and_then(Value::as_str) {
        out["zh"] = Value::String(v.to_string());
    }
    Some(out)
}

pub fn resolve_localized(v: &Value, locale: Locale) -> Option<String> {
    match locale {
        Locale::Zh => v
            .get("zh")
            .and_then(Value::as_str)
            .or_else(|| v.get("en").and_then(Value::as_str)),
        Locale::En => v.get("en").and_then(Value::as_str),
    }
    .map(|s| s.to_string())
}
