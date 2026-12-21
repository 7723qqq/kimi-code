//! Port of `packages/app-core/src/lib/modelSwitchConfirm.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn normalize_model_switch(raw: &Value) -> Value {
    if !raw.is_object() {
        return json!({ "enable": false, "rules": [] });
    }
    let enable = raw.get("enable").and_then(Value::as_bool) == Some(true);
    let mut rules: Vec<Value> = Vec::new();
    if let Some(arr) = raw.get("rules").and_then(Value::as_array) {
        for entry in arr {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let parse_ids = |v: Option<&Value>| -> Option<Value> {
                match v {
                    Some(Value::String(s)) => Some(Value::String(s.clone())),
                    Some(Value::Array(a)) => {
                        if a.is_empty()
                            || !a.iter().all(|x| x.is_string())
                        {
                            None
                        } else {
                            Some(Value::Array(a.clone()))
                        }
                    }
                    _ => None,
                }
            };
            let (Some(from), Some(to)) = (parse_ids(obj.get("from")), parse_ids(obj.get("to")))
            else {
                continue;
            };
            let session_type_raw = obj.get("session_type").and_then(Value::as_str);
            if session_type_raw.is_some()
                && !matches!(session_type_raw, Some("old") | Some("new") | Some("all"))
            {
                continue;
            }
            let mut hint: Option<Value> = None;
            let mut invalid = false;
            if let Some(h) = obj.get("hint") {
                match norm_localized(h) {
                    Some(v) => hint = Some(v),
                    None => invalid = true,
                }
            }
            let mut warning: Option<Value> = None;
            if let Some(w) = obj.get("warning") {
                match norm_localized(w) {
                    Some(v) => warning = Some(v),
                    None => invalid = true,
                }
            }
            if invalid {
                continue;
            }
            let mut rule = json!({
                "from": from,
                "to": to,
                "session_type": session_type_raw.unwrap_or("all"),
            });
            if let Some(h) = hint {
                rule["hint"] = h;
            }
            if let Some(w) = warning {
                rule["warning"] = w;
            }
            rules.push(rule);
        }
    }
    json!({ "enable": enable, "rules": rules })
}
