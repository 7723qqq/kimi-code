//! Port of packages/app-core/src/lib/providerModelsFetch.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::packages::product::src::provider_models::common::candidates::build_models_url_candidates;
use crate::packages::product::src::provider_models::common::headers::{
    build_models_request_headers, sanitize_models_headers, sensitive_models_header_values,
};
use crate::packages::product::src::provider_models::common::parse::{
    classify_models_response, describe_models_network_error, is_models_timeout_error,
    redact_api_key, ModelsClassification,
};
use crate::packages::product::src::provider_models::common::types::{
    FetchModelsErrorKind, FetchProviderModelsInput, FetchProviderModelsResult,
    FETCH_MODELS_TIMEOUT_MS,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-core/src/lib/providerModelsFetch.ts";

pub fn default_models_base_url(r#type: &str) -> Option<&'static str> {
    match r#type {
        "openai" | "openai_responses" => Some("https://api.openai.com/v1"),
        "anthropic" => Some("https://api.anthropic.com"),
        "google-genai" => Some("https://generativelanguage.googleapis.com"),
        _ => None,
    }
}

/// Result of a single fetch attempt: either an HTTP response or a transport
/// error whose JSON shape mirrors the JS error (`name`/`code`/`cause`...).
pub struct ModelsFetchResponse {
    pub status: u16,
    pub body: String,
}

pub type ModelsFetchImpl<'a> =
    &'a dyn Fn(&str, &[(String, String)], u64) -> Result<ModelsFetchResponse, Value>;

/// Daemon error shape for `createWebModelsFetchImpl`.
#[derive(Clone, Debug)]
pub struct DaemonApiError {
    pub code: Option<u16>,
    pub message: String,
}

fn is_daemon_request_rejection(code: Option<u16>) -> bool {
    matches!(code, Some(40001) | Some(40003) | Some(40412))
}

pub fn create_web_models_fetch_impl(
    error: &Value,
    input: &FetchProviderModelsInput,
) -> FetchProviderModelsResult {
    map_daemon_fetch_error(error, input)
}

fn desktop_bridge_impl(available: bool) -> bool {
    available
}

pub fn fetch_provider_models(
    input: &FetchProviderModelsInput,
    impl_fn: Option<ModelsFetchImpl<'_>>,
) -> FetchProviderModelsResult {
    match impl_fn {
        Some(f) => fetch_provider_models_with_impl(input, f),
        None => fetch_provider_models_no_transport(),
    }
}

/// Runs `impl` over candidates; mirrors `fetchProviderModels` when an impl is present.
pub fn fetch_provider_models_with_impl(
    input: &FetchProviderModelsInput,
    impl_fn: ModelsFetchImpl<'_>,
) -> FetchProviderModelsResult {
    let api_key = input.api_key.as_deref().unwrap_or("").trim().to_string();
    let candidates = build_models_url_candidates(&input.base_url, &input.r#type);
    if candidates.is_empty() {
        return FetchProviderModelsResult::Err {
            kind: FetchModelsErrorKind::NotFound,
            status: None,
            detail: None,
        };
    }
    let mut headers = sanitize_models_headers(Some(&input.headers));
    for (name, value) in build_models_request_headers(&input.r#type, &api_key) {
        if let Some(existing) = headers.iter_mut().find(|(k, _)| *k == name) {
            existing.1 = value;
        } else {
            headers.push((name, value));
        }
    }
    let header_secrets = sensitive_models_header_values(Some(&headers));
    let timeout_ms = input.timeout_ms.unwrap_or(FETCH_MODELS_TIMEOUT_MS);
    for url in candidates {
        let res = match impl_fn(&url, &headers, timeout_ms) {
            Ok(res) => res,
            Err(error) => {
                let kind = if is_models_timeout_error(&error, 0) {
                    FetchModelsErrorKind::Timeout
                } else {
                    FetchModelsErrorKind::Network
                };
                return FetchProviderModelsResult::Err {
                    kind,
                    status: None,
                    detail: Some(describe_models_network_error(
                        &error,
                        Some(&api_key),
                        &header_secrets,
                    )),
                };
            }
        };
        match classify_models_response(res.status, &res.body, Some(&api_key), &header_secrets) {
            ModelsClassification::NextCandidate => continue,
            ModelsClassification::Result(result) => return result,
        }
    }
    FetchProviderModelsResult::Err {
        kind: FetchModelsErrorKind::NotFound,
        status: None,
        detail: None,
    }
}

/// TS `fetchProviderModels` when neither an impl nor an api is available.
pub fn fetch_provider_models_no_transport() -> FetchProviderModelsResult {
    FetchProviderModelsResult::Err {
        kind: FetchModelsErrorKind::Network,
        status: None,
        detail: Some("Fetching provider models requires a server connection".to_string()),
    }
}

/// Web-daemon fallback: maps daemon failures exactly like `createWebModelsFetchImpl`.
pub fn map_daemon_fetch_error(
    error: &Value,
    input: &FetchProviderModelsInput,
) -> FetchProviderModelsResult {
    let api_key = input.api_key.as_deref().unwrap_or("").trim().to_string();
    let header_secrets = sensitive_models_header_values(Some(&input.headers));
    if is_models_timeout_error(error, 0) {
        return FetchProviderModelsResult::Err {
            kind: FetchModelsErrorKind::Timeout,
            status: None,
            detail: Some(describe_models_network_error(
                error,
                Some(&api_key),
                &header_secrets,
            )),
        };
    }
    let daemon_code = error
        .get("code")
        .and_then(|v| v.as_u64())
        .map(|c| c as u16);
    let is_daemon_api_error = error.get("name").and_then(|v| v.as_str()) == Some("DaemonApiError");
    if is_daemon_api_error {
        let is_http_status = matches!(daemon_code, Some(c) if (100..600).contains(&c));
        let message = error.get("message").and_then(|v| v.as_str()).unwrap_or("");
        return FetchProviderModelsResult::Err {
            kind: if is_daemon_request_rejection(daemon_code) {
                FetchModelsErrorKind::NotFound
            } else {
                FetchModelsErrorKind::Http
            },
            status: if is_http_status { daemon_code } else { None },
            detail: Some(redact_api_key(message, Some(&api_key), &header_secrets)),
        };
    }
    FetchProviderModelsResult::Err {
        kind: FetchModelsErrorKind::Network,
        status: None,
        detail: Some(describe_models_network_error(
            error,
            Some(&api_key),
            &header_secrets,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::product::src::provider_models::common::types::FetchedProviderModel;
    use crate::prelude::json;

    fn input(base_url: &str, r#type: &str) -> FetchProviderModelsInput {
        FetchProviderModelsInput {
            r#type: r#type.into(),
            base_url: base_url.into(),
            api_key: Some(" k ".into()),
            provider_id: None,
            headers: vec![],
            timeout_ms: None,
        }
    }

    #[core::prelude::v1::test]
    fn default_base_urls() {
        assert_eq!(default_models_base_url("openai"), Some("https://api.openai.com/v1"));
        assert_eq!(default_models_base_url("anthropic"), Some("https://api.anthropic.com"));
        assert_eq!(default_models_base_url("x"), None);
    }

    #[core::prelude::v1::test]
    fn walks_candidates_on_404_and_returns_models() {
        use std::cell::RefCell;
        let seen = RefCell::new(Vec::new());
        let impl_fn = |url: &str, headers: &[(String, String)], _timeout: u64| {
            seen.borrow_mut().push(url.to_string());
            assert!(headers.iter().any(|(k, v)| k == "authorization" && v == "Bearer k"));
            if url.ends_with("/v1/models") && seen.borrow().len() == 1 {
                Ok(ModelsFetchResponse { status: 404, body: String::new() })
            } else {
                Ok(ModelsFetchResponse { status: 200, body: "{\"data\":[{\"id\":\"m1\"}]}".into() })
            }
        };
        let result = fetch_provider_models_with_impl(
            &input("https://api.x/anthropic", "openai"),
            &impl_fn,
        );
        let expected = FetchProviderModelsResult::Ok {
            models: vec![FetchedProviderModel { id: "m1".into(), owned_by: None }],
        };
        assert_eq!(result, expected);
        assert_eq!(seen.borrow().len(), 2);
        let result = fetch_provider_models_with_impl(&input("  ", "openai"), &impl_fn);
        assert!(matches!(result, FetchProviderModelsResult::Err { kind: FetchModelsErrorKind::NotFound, .. }));
    }

    #[core::prelude::v1::test]
    fn timeout_error_maps_to_timeout_kind() {
        let impl_fn = |_url: &str, _h: &[(String, String)], _t: u64| -> Result<ModelsFetchResponse, Value> {
            Err(json!({"name": "TimeoutError"}))
        };
        let result = fetch_provider_models_with_impl(&input("https://x", "openai"), &impl_fn);
        assert!(matches!(result, FetchProviderModelsResult::Err { kind: FetchModelsErrorKind::Timeout, .. }));
        let err = json!({"name": "DaemonApiError", "code": 40001, "message": "rejected for k"});
        let mapped = map_daemon_fetch_error(&err, &input("https://x", "openai"));
        match mapped {
            FetchProviderModelsResult::Err { kind, detail, .. } => {
                assert_eq!(kind, FetchModelsErrorKind::NotFound);
                assert!(!detail.unwrap_or_default().contains(" k"));
            }
            _ => panic!("expected error"),
        }
    }
}