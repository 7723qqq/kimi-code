//! Port of packages/product/src/provider-models/common/parse.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use super::types::{FetchedProviderModel, FetchModelsErrorKind, FetchProviderModelsResult};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/product/src/provider-models/common/parse.ts";
pub const NEXT_MODELS_CANDIDATE: &str = "nextCandidate";

fn model_id_from_entry(entry: &Value) -> Option<FetchedProviderModel> {
    let record = entry.as_object()?;
    let raw = record
        .get("slug")
        .or_else(|| record.get("id"))
        .or_else(|| record.get("name"))?;
    let raw = raw.as_str()?;
    let stripped = raw.strip_prefix("models/").unwrap_or(raw);
    let id = stripped.trim();
    if id.is_empty() {
        return None;
    }
    let owned_by = record
        .get("owned_by")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Some(FetchedProviderModel {
        id: id.to_string(),
        owned_by,
    })
}

pub fn parse_models_response_body(body: &str) -> Option<Vec<FetchedProviderModel>> {
    let json: Value = serde_json::from_str(body).ok()?;
    let record = json.as_object()?;
    let entries = record
        .get("data")
        .and_then(|v| v.as_array())
        .or_else(|| record.get("models").and_then(|v| v.as_array()))?;
    let mut models: Vec<FetchedProviderModel> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for entry in entries {
        let Some(parsed) = model_id_from_entry(entry) else {
            continue;
        };
        if seen.contains(&parsed.id) {
            continue;
        }
        seen.push(parsed.id.clone());
        models.push(parsed);
    }
    models.sort_by(|a, b| a.id.to_lowercase().cmp(&b.id.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    Some(models)
}

fn percent_encode(secret: &str) -> String {
    let mut out = String::new();
    for b in secret.bytes() {
        let c = b as char;
        if b.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')') {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn redact_api_key(text: &str, api_key: Option<&str>, header_secrets: &[String]) -> String {
    let mut secrets: Vec<String> = Vec::new();
    if let Some(key) = api_key.map(|s| s.trim()) {
        if !key.is_empty() {
            secrets.push(key.to_string());
        }
    }
    for secret in header_secrets {
        let trimmed = secret.trim();
        if !trimmed.is_empty() && !secrets.iter().any(|s| s == trimmed) {
            secrets.push(trimmed.to_string());
        }
    }
    secrets.sort_by(|a, b| b.len().cmp(&a.len()));
    let mut out = text.to_string();
    for secret in secrets {
        out = out.replace(&secret, "[REDACTED]");
        let encoded = percent_encode(&secret);
        if encoded != secret {
            out = out.replace(&encoded, "[REDACTED]");
        }
    }
    out
}

fn value_str<'a>(err: &'a Value, key: &str) -> Option<&'a str> {
    err.get(key).and_then(|v| v.as_str())
}

pub fn is_models_timeout_error(err: &Value, depth: u32) -> bool {
    if depth > 4 || !err.is_object() {
        return false;
    }
    if matches!(value_str(err, "name"), Some("TimeoutError") | Some("AbortError")) {
        return true;
    }
    if matches!(
        value_str(err, "code"),
        Some("UND_ERR_HEADERS_TIMEOUT") | Some("UND_ERR_CONNECT_TIMEOUT") | Some("ETIMEDOUT")
    ) {
        return true;
    }
    if let Some(Value::Array(items)) = err.get("errors") {
        if items.iter().any(|item| is_models_timeout_error(item, depth + 1)) {
            return true;
        }
    }
    match err.get("cause") {
        Some(cause) if !std::ptr::eq(cause as *const Value, err as *const Value) => {
            is_models_timeout_error(cause, depth + 1)
        }
        _ => false,
    }
}

fn collect_error_messages(err: &Value, depth: u32, out: &mut Vec<String>) {
    if depth > 3 || !err.is_object() {
        return;
    }
    let code = value_str(err, "code").filter(|s| !s.is_empty());
    let raw_message = value_str(err, "message")
        .filter(|s| !s.is_empty() && *s != "fetch failed");
    let own: Option<String> = match raw_message {
        Some(msg) => match code {
            Some(c) if !msg.contains(c) => Some(format!("{c}: {msg}")),
            _ => Some(msg.to_string()),
        },
        None => code.map(|c| c.to_string()),
    };
    if let Some(own) = own {
        out.push(own);
    }
    if let Some(Value::Array(items)) = err.get("errors") {
        for item in items {
            collect_error_messages(item, depth + 1, out);
        }
    } else if let Some(cause) = err.get("cause") {
        collect_error_messages(cause, depth + 1, out);
    }
}

pub fn describe_models_network_error(err: &Value, api_key: Option<&str>, header_secrets: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    collect_error_messages(err, 0, &mut parts);
    if parts.is_empty() {
        if let Some(msg) = value_str(err, "message") {
            if !msg.is_empty() {
                parts.push(msg.to_string());
            }
        }
    }
    if parts.is_empty() {
        if let Some(s) = err.as_str() {
            if !s.is_empty() {
                parts.push(s.to_string());
            }
        }
    }
    let mut unique: Vec<String> = Vec::new();
    for p in parts {
        if !unique.contains(&p) {
            unique.push(p);
        }
    }
    let detail = if unique.is_empty() {
        "Network request failed".to_string()
    } else {
        unique.into_iter().take(2).collect::<Vec<_>>().join("; ")
    };
    let redacted = redact_api_key(&detail, api_key, header_secrets);
    redacted.chars().take(512).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelsClassification {
    NextCandidate,
    Result(FetchProviderModelsResult),
}

pub fn classify_models_response(
    status: u16,
    body: &str,
    api_key: Option<&str>,
    header_secrets: &[String],
) -> ModelsClassification {
    if status == 401 || status == 403 {
        let reason = if status == 401 { "Unauthorized" } else { "Forbidden" };
        return ModelsClassification::Result(FetchProviderModelsResult::Err {
            kind: FetchModelsErrorKind::Auth,
            status: Some(status),
            detail: Some(format!("Upstream returned HTTP {status} ({reason})")),
        });
    }
    if status == 404 || status == 405 {
        return ModelsClassification::NextCandidate;
    }
    if !(200..300).contains(&status) {
        let detail: String = redact_api_key(body, api_key, header_secrets)
            .chars()
            .take(512)
            .collect();
        return ModelsClassification::Result(FetchProviderModelsResult::Err {
            kind: FetchModelsErrorKind::Http,
            status: Some(status),
            detail: if detail.is_empty() { None } else { Some(detail) },
        });
    }
    match parse_models_response_body(body) {
        Some(models) => ModelsClassification::Result(FetchProviderModelsResult::Ok { models }),
        None => ModelsClassification::Result(FetchProviderModelsResult::Err {
            kind: FetchModelsErrorKind::Parse,
            status: None,
            detail: Some("Expected a JSON object with a data or models array".to_string()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::json;

    #[core::prelude::v1::test]
    fn parses_and_sorts_dedupes_models() {
        let models = parse_models_response_body(
            r#"{"data":[{"id":"models/z"},{"slug":"a","owned_by":"o"},{"name":"z"},{"id":"  "},3]}"#,
        )
        .unwrap();
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "z"]);
        assert_eq!(models[0].owned_by.as_deref(), Some("o"));
        assert!(parse_models_response_body("not json").is_none());
        assert!(parse_models_response_body("[]").is_none());
        assert!(parse_models_response_body(r#"{"x":[]}"#).is_none());
    }

    #[core::prelude::v1::test]
    fn redacts_longest_secret_first_and_encoded_form() {
        let out = redact_api_key("key abc def%20x", Some(" abc "), &["def x".to_string()]);
        assert!(!out.contains("abc"));
        assert!(out.contains("[REDACTED]"));
    }

    #[core::prelude::v1::test]
    fn describes_nested_timeout_and_errors() {
        let err = json!({"cause": {"name": "TimeoutError"}});
        assert!(is_models_timeout_error(&err, 0));
        let err = json!({"code": "ECONNRESET", "message": "fetch failed", "cause": {"message": "reset"}});
        assert_eq!(
            describe_models_network_error(&err, None, &[]),
            "ECONNRESET; reset"
        );
        assert_eq!(describe_models_network_error(&json!({}), None, &[]), "Network request failed");
    }

    #[core::prelude::v1::test]
    fn classifies_http_statuses() {
        assert_eq!(
            classify_models_response(401, "", None, &[]),
            ModelsClassification::Result(FetchProviderModelsResult::Err {
                kind: FetchModelsErrorKind::Auth,
                status: Some(401),
                detail: Some("Upstream returned HTTP 401 (Unauthorized)".into()),
            })
        );
        assert_eq!(classify_models_response(404, "", None, &[]), ModelsClassification::NextCandidate);
        assert_eq!(classify_models_response(405, "", None, &[]), ModelsClassification::NextCandidate);
        assert!(matches!(
            classify_models_response(500, "boom", None, &[]),
            ModelsClassification::Result(FetchProviderModelsResult::Err { kind: FetchModelsErrorKind::Http, status: Some(500), .. })
        ));
        assert!(matches!(
            classify_models_response(200, "{\"data\":[]}", None, &[]),
            ModelsClassification::Result(FetchProviderModelsResult::Ok { .. })
        ));
    }
}