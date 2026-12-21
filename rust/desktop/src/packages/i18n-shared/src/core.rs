//! Port of `packages/i18n-shared/src/core.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use super::types::MessageValue;
use std::collections::HashMap;

pub const TS_SOURCE: &str = "packages/i18n-shared/src/core.ts";
pub const TS_LINES: usize = 66;

pub fn resolve_message(data: &MessageValue, key: &str) -> Option<String> {
    let mut current = data;
    for part in key.split('.') {
        if current.is_string() {
            return None;
        }
        current = current.as_object()?.get(part)?;
    }
    current.as_str().map(|s| s.to_string())
}

pub fn interpolate(template: &str, params: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some(rel_end) = template[i + 2..].find("}}") {
                let name = &template[i + 2..i + 2 + rel_end];
                let valid = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
                if valid {
                    if let Some(value) = params.get(name) {
                        out.push_str(value);
                    } else {
                        out.push_str("{{");
                        out.push_str(name);
                        out.push_str("}}");
                    }
                    i += 2 + rel_end + 2;
                    continue;
                }
            }
        }
        let ch = template[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn translate(
    locale_data: &MessageValue,
    fallback_data: &MessageValue,
    key: &str,
    params: Option<&HashMap<String, String>>,
) -> String {
    let raw = resolve_message(locale_data, key)
        .or_else(|| resolve_message(fallback_data, key))
        .unwrap_or_else(|| key.to_string());
    match params {
        Some(p) => interpolate(&raw, p),
        None => raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn resolve_walks_tree() {
        let data = json!({"common": {"ok": "OK"}, "n": 4});
        assert_eq!(resolve_message(&data, "common.ok").as_deref(), Some("OK"));
        assert_eq!(resolve_message(&data, "common"), None);
        assert_eq!(resolve_message(&data, "common.missing"), None);
        assert_eq!(resolve_message(&data, "n"), None);
    }

    #[core::prelude::v1::test]
    fn interpolates_known_and_unknown() {
        let mut params = HashMap::new();
        params.insert("n".to_string(), "3".to_string());
        assert_eq!(interpolate("{{n}} of {{missing}}", &params), "3 of {{missing}}");
        assert_eq!(interpolate("plain {{ bad }}", &params), "plain {{ bad }}");
    }

    #[core::prelude::v1::test]
    fn translate_falls_back_to_key() {
        let en = json!({"a": "hello {{name}}"});
        let zh = json!({});
        let mut params = HashMap::new();
        params.insert("name".to_string(), "Kim".to_string());
        assert_eq!(translate(&zh, &en, "a", Some(&params)), "hello Kim");
        assert_eq!(translate(&zh, &en, "b", None), "b");
    }
}