//! Port of packages/product/src/provider-models/common/headers.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/product/src/provider-models/common/headers.ts";

const BLOCKED_REQUEST_HEADERS: &[&str] = &[
    "connection",
    "content-length",
    "cookie",
    "host",
    "keep-alive",
    "origin",
    "referer",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn is_header_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(&b)
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(is_header_name_byte)
}

pub fn build_models_request_headers(r#type: &str, api_key: &str) -> Vec<(String, String)> {
    let key = api_key.trim();
    if r#type == "anthropic" {
        let mut out = Vec::new();
        if !key.is_empty() {
            out.push(("x-api-key".to_string(), key.to_string()));
        }
        out.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
        out.push((
            "anthropic-dangerous-direct-browser-access".to_string(),
            "true".to_string(),
        ));
        return out;
    }
    if r#type == "google-genai" {
        if key.is_empty() {
            return Vec::new();
        }
        return vec![("x-goog-api-key".to_string(), key.to_string())];
    }
    if key.is_empty() {
        Vec::new()
    } else {
        vec![("authorization".to_string(), format!("Bearer {key}"))]
    }
}

pub fn sanitize_models_headers(headers: Option<&[(String, String)]>) -> Vec<(String, String)> {
    let Some(headers) = headers else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for (raw_name, raw_value) in headers {
        let name = raw_name.trim().to_ascii_lowercase();
        if !valid_header_name(&name) {
            continue;
        }
        if BLOCKED_REQUEST_HEADERS.contains(&name.as_str())
            || name.starts_with("sec-")
            || name.starts_with("proxy-")
        {
            continue;
        }
        if raw_value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
            continue;
        }
        if let Some(existing) = out.iter_mut().find(|(k, _)| *k == name) {
            existing.1 = raw_value.trim().to_string();
        } else {
            out.push((name, raw_value.trim().to_string()));
        }
    }
    out
}

const CROSS_ORIGIN_SAFE_HEADERS: &[&str] = &[
    "accept",
    "anthropic-version",
    "anthropic-dangerous-direct-browser-access",
];

pub fn without_credential_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            CROSS_ORIGIN_SAFE_HEADERS.contains(&name.to_lowercase().as_str())
        })
        .cloned()
        .collect()
}

const DIAGNOSTIC_NON_SECRET_HEADERS: &[&str] = &[
    "accept",
    "accept-encoding",
    "accept-language",
    "anthropic-dangerous-direct-browser-access",
    "anthropic-version",
    "cache-control",
    "content-type",
    "user-agent",
];

const MIN_DIAGNOSTIC_SECRET_LENGTH: usize = 4;

pub fn sensitive_models_header_values(headers: Option<&[(String, String)]>) -> Vec<String> {
    let Some(headers) = headers else {
        return Vec::new();
    };
    let mut values: Vec<String> = Vec::new();
    let mut push_unique = |v: String| {
        if !values.contains(&v) {
            values.push(v);
        }
    };
    for (raw_name, raw_value) in headers {
        let name = raw_name.trim().to_ascii_lowercase();
        if DIAGNOSTIC_NON_SECRET_HEADERS.contains(&name.as_str()) {
            continue;
        }
        let value = raw_value.trim();
        if value.len() >= MIN_DIAGNOSTIC_SECRET_LENGTH {
            push_unique(value.to_string());
        }
        if (name == "authorization" || name == "proxy-authorization") && value.contains(' ') {
            if let Some(idx) = value.find(' ') {
                let credential = value[idx + 1..].trim();
                if credential.len() >= MIN_DIAGNOSTIC_SECRET_LENGTH {
                    push_unique(credential.to_string());
                }
            }
        }
    }
    values.sort_by(|a, b| b.len().cmp(&a.len()));
    values
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, build_models_request_headers, sanitize_models_headers, without_credential_headers, sensitive_models_header_values};

    #[core::prelude::v1::test]
    fn builds_provider_specific_headers() {
        assert_eq!(
            build_models_request_headers("anthropic", " k "),
            vec![
                ("x-api-key".to_string(), "k".to_string()),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
                (
                    "anthropic-dangerous-direct-browser-access".to_string(),
                    "true".to_string()
                ),
            ]
        );
        assert!(build_models_request_headers("anthropic", " ").len() == 2);
        assert_eq!(
            build_models_request_headers("google-genai", "g"),
            vec![("x-goog-api-key".to_string(), "g".to_string())]
        );
        assert_eq!(
            build_models_request_headers("openai", "o"),
            vec![("authorization".to_string(), "Bearer o".to_string())]
        );
        assert!(build_models_request_headers("openai", "").is_empty());
    }

    #[core::prelude::v1::test]
    fn sanitizes_headers() {
        let input = vec![
            (" Host ".to_string(), "x".to_string()),
            ("X-Custom".to_string(), " v ".to_string()),
            ("Sec-Foo".to_string(), "x".to_string()),
            ("x-bad".to_string(), "a\nb".to_string()),
        ];
        assert_eq!(
            sanitize_models_headers(Some(&input)),
            vec![("x-custom".to_string(), "v".to_string())]
        );
    }

    #[core::prelude::v1::test]
    fn sensitive_values_sorted_by_length() {
        let input = vec![
            ("authorization".to_string(), "Bearer abcdef".to_string()),
            ("x-key".to_string(), "abc".to_string()),
            ("x-key2".to_string(), "abcde".to_string()),
        ];
        assert_eq!(
            sensitive_models_header_values(Some(&input)),
            vec!["Bearer abcdef".to_string(), "abcdef".to_string(), "abcde".to_string()]
        );
    }
}