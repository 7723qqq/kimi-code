//! Ported from apps/desktop/src/main/system/provider-models-fetch.ts (79 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const MAX_TIMEOUT_MS: i64 = 30_000;
pub const MAX_HEADERS: usize = 64;
pub const MAX_HEADER_NAME_LENGTH: usize = 256;
pub const MAX_HEADER_VALUE_LENGTH: usize = 16_384;
pub const MAX_BODY_LENGTH: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderModelsFetchRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub timeout_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderModelsFetchResult {
    Ok { status: u16, body: String },
    Timeout,
    Network,
}

/// provider-models-fetch.ts: asProviderModelsFetchRequest
pub fn as_provider_models_fetch_request(value: &Value) -> Option<ProviderModelsFetchRequest> {
    let obj = value.as_object()?;
    let url = obj.get("url")?.as_str()?;
    if url.is_empty() {
        return None;
    }
    let parsed = normalize_http_url(url)?;
    let mut headers: Vec<(String, String)> = Vec::new();
    if let Some(raw_headers) = obj.get("headers") {
        let map = raw_headers.as_object()?;
        if map.len() > MAX_HEADERS {
            return None;
        }
        for (name, header_value) in map {
            let text = header_value.as_str()?;
            if name.len() > MAX_HEADER_NAME_LENGTH || text.len() > MAX_HEADER_VALUE_LENGTH {
                return None;
            }
            headers.push((name.clone(), text.to_string()));
        }
    }
    let timeout_ms = match obj.get("timeoutMs").and_then(|v| v.as_f64()) {
        Some(raw) if raw.is_finite() => (raw.floor() as i64).clamp(1, MAX_TIMEOUT_MS),
        _ => MAX_TIMEOUT_MS,
    };
    Some(ProviderModelsFetchRequest { url: parsed, headers, timeout_ms })
}

/// `new URL(url)` plus `parsed.toString()`: scheme and host are lowercased,
/// the path defaults to `/`, and a default port is dropped.
fn normalize_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let scheme_end = trimmed.find("://")?;
    let scheme = trimmed[..scheme_end].to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let rest = &trimmed[scheme_end + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let (host, port) = match authority.rfind(':') {
        Some(idx) if authority[idx + 1..].chars().all(|c| c.is_ascii_digit()) => {
            (&authority[..idx], Some(&authority[idx + 1..]))
        }
        _ => (authority, None),
    };
    if host.is_empty() {
        return None;
    }
    let default_port = if scheme == "https" { "443" } else { "80" };
    let mut out = format!("{scheme}://{}", host.to_ascii_lowercase());
    if let Some(port) = port {
        if port != default_port {
            out.push(':');
            out.push_str(port);
        }
    }
    let mut tail = if authority_end < rest.len() { &rest[authority_end..] } else { "" };
    if tail.is_empty() || tail.starts_with(['?', '#']) {
        out.push('/');
    }
    if let Some(idx) = tail.find('#') {
        tail = &tail[..idx];
    }
    out.push_str(tail);
    Some(out)
}

/// provider-models-fetch.ts: fetchProviderModelsViaNet (blocking port).
pub fn fetch_provider_models_via_net(request: &ProviderModelsFetchRequest) -> ProviderModelsFetchResult {
    let client = match reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_millis(request.timeout_ms.max(1) as u64))
        .build()
    {
        Ok(client) => client,
        Err(_) => return ProviderModelsFetchResult::Network,
    };
    let mut builder = client.get(&request.url);
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    match builder.send() {
        Ok(response) => {
            let status = response.status().as_u16();
            let mut body = response.text().unwrap_or_default();
            if body.len() > MAX_BODY_LENGTH {
                body.truncate(MAX_BODY_LENGTH);
            }
            ProviderModelsFetchResult::Ok { status, body }
        }
        Err(err) => {
            if err.is_timeout() {
                ProviderModelsFetchResult::Timeout
            } else {
                ProviderModelsFetchResult::Network
            }
        }
    }
}

pub fn provider_models_fetch_self_checks() -> Result<(), String> {
    let valid = json!({
        "url": "https://Example.COM:443/v1/models",
        "headers": {"X-A": "1"},
        "timeoutMs": 5000
    });
    let request = as_provider_models_fetch_request(&valid)
        .ok_or_else(|| "valid request rejected".to_string())?;
    if request.url != "https://example.com/v1/models" {
        return Err(format!("normalized url: {}", request.url));
    }
    if request.timeout_ms != 5000 || request.headers != vec![("X-A".to_string(), "1".to_string())] {
        return Err("headers/timeout".into());
    }
    let clamped = json!({"url": "http://localhost:8080/v1/models", "timeoutMs": 10_000_000});
    if as_provider_models_fetch_request(&clamped).map(|r| r.timeout_ms) != Some(MAX_TIMEOUT_MS) {
        return Err("timeout clamp".into());
    }
    let floored = json!({"url": "http://localhost:8080/v1/models", "timeoutMs": 0});
    if as_provider_models_fetch_request(&floored).map(|r| r.timeout_ms) != Some(1) {
        return Err("timeout floor".into());
    }
    let rejected: Vec<Value> = vec![
        json!(null),
        json!([]),
        json!({}),
        json!({"url": ""}),
        json!({"url": "ftp://example.com/x"}),
        json!({"url": "http://example.com/x", "headers": []}),
        json!({"url": "http://example.com/x", "headers": {"a": 1}}),
    ];
    for value in rejected {
        if as_provider_models_fetch_request(&value).is_some() {
            return Err(format!("should reject: {value}"));
        }
    }
    Ok(())
}
