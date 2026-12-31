//! Ported from apps/desktop/src/main/server/region.ts (136 lines).
//! The network refresh is a blocking port; the region cache, source
//! sanitization and envelope parsing are the observable logic.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::shell::external_links::ServerRequestTarget;
use std::sync::Mutex;

pub const REGION_FETCH_TIMEOUT_MS: u64 = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerRegion {
    MainlandCn,
    Global,
}

impl ServerRegion {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MainlandCn => "mainland-cn",
            Self::Global => "global",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerRegionProfile {
    pub cdn_base: &'static str,
    pub site_base: &'static str,
}

/// region.ts: SERVER_REGION_PROFILES
pub const SERVER_REGION_PROFILES: [(ServerRegion, ServerRegionProfile); 2] = [
    (
        ServerRegion::MainlandCn,
        ServerRegionProfile { cdn_base: "https://code.kimi.com/kimi-code", site_base: "https://www.kimi.com" },
    ),
    (
        ServerRegion::Global,
        ServerRegionProfile { cdn_base: "https://code.kimi.ai/kimi-code", site_base: "https://www.kimi.ai" },
    ),
];

pub fn server_region_profile(region: ServerRegion) -> ServerRegionProfile {
    SERVER_REGION_PROFILES
        .iter()
        .find(|(r, _)| *r == region)
        .map(|(_, profile)| *profile)
        .unwrap_or(SERVER_REGION_PROFILES[0].1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRegionSource {
    pub origin: String,
    pub token: Option<String>,
    pub basic_auth: Option<String>,
}

struct RegionState {
    cached: ServerRegion,
    source: Option<ServerRegionSource>,
    refresh_seq: u64,
}

fn region_state() -> &'static Mutex<RegionState> {
    static STATE: std::sync::OnceLock<Mutex<RegionState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(RegionState { cached: ServerRegion::MainlandCn, source: None, refresh_seq: 0 })
    })
}

fn region_cv() -> &'static std::sync::Condvar {
    static CV: std::sync::OnceLock<std::sync::Condvar> = std::sync::OnceLock::new();
    CV.get_or_init(std::sync::Condvar::new)
}

/// region.ts: getServerRegion
pub fn get_server_region() -> ServerRegion {
    region_state().lock().unwrap().cached
}

/// region.ts: setServerRegionSource — strips userinfo into a Basic auth header
/// and clears search/hash.
pub fn set_server_region_source(origin: &str, token: Option<String>) {
    let mut sanitized = origin.to_string();
    let mut basic_auth = None;
    if let Some(scheme_end) = origin.find("://") {
        let rest = &origin[scheme_end + 3..];
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at) = authority.rfind('@') {
            let userinfo = &authority[..at];
            let (user, password) = match userinfo.split_once(':') {
                Some((u, p)) => (u, p),
                None => (userinfo, ""),
            };
            let credentials = format!("{}:{}", percent_decode(user), percent_decode(password));
            basic_auth = Some(format!("Basic {}", base64_encode(credentials.as_bytes())));
            let host = &authority[at + 1..];
            let mut path = if authority_end < rest.len() { &rest[authority_end..] } else { "" };
            if let Some(idx) = path.find(['?', '#']) {
                path = &path[..idx];
            }
            sanitized = format!("{}://{}{}", &origin[..scheme_end], host, path.trim_end_matches('/'));
        }
    }
    let mut state = region_state().lock().unwrap();
    state.source = Some(ServerRegionSource { origin: sanitized, token, basic_auth });
    state.refresh_seq += 1;
    region_cv().notify_all();
}

/// region.ts: whenServerRegionSource — waits until `regionSource` is set or `timeout_ms` elapses.
pub fn when_server_region_source(timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut state = region_state().lock().unwrap();
    while state.source.is_none() {
        let now = std::time::Instant::now();
        if now >= deadline {
            return false;
        }
        let (next, _) = region_cv().wait_timeout(state, deadline - now).unwrap();
        state = next;
    }
    true
}

pub fn begin_server_region_refresh() -> (u64, Option<ServerRegionSource>) {
    let mut state = region_state().lock().unwrap();
    state.refresh_seq += 1;
    (state.refresh_seq, state.source.clone())
}

pub fn apply_server_region_response_if_current(
    seq: u64,
    source: &ServerRegionSource,
    body: &Value,
) -> Option<ServerRegion> {
    let region = parse_server_region_envelope(body)?;
    let mut state = region_state().lock().unwrap();
    if state.refresh_seq != seq || state.source.as_ref() != Some(source) || region == state.cached {
        return None;
    }
    state.cached = region;
    Some(region)
}

/// region.ts: updateServerRegionToken
pub fn update_server_region_token(token: &str) {
    let mut state = region_state().lock().unwrap();
    if let Some(source) = state.source.as_mut() {
        source.token = Some(token.to_string());
    }
}

/// region.ts: serverRequestTarget
pub fn server_request_target() -> Option<ServerRequestTarget> {
    let state = region_state().lock().unwrap();
    let source = state.source.as_ref()?;
    let authorization = source
        .token
        .as_ref()
        .map(|token| format!("Bearer {token}"))
        .or_else(|| source.basic_auth.clone());
    Some(ServerRequestTarget { base_url: source.origin.clone(), authorization })
}

/// region.ts: parseServerRegionEnvelope
pub fn parse_server_region_envelope(body: &Value) -> Option<ServerRegion> {
    let data = body.as_object()?.get("data")?.as_object()?;
    match data.get("region")?.as_str()? {
        "mainland-cn" => Some(ServerRegion::MainlandCn),
        "global" => Some(ServerRegion::Global),
        _ => None,
    }
}

/// region.ts: refreshServerRegion — the response only replaces the cached
/// region when the envelope parses and the source is still current.
pub fn apply_server_region_response(body: &Value) -> Option<ServerRegion> {
    let region = parse_server_region_envelope(body)?;
    let mut state = region_state().lock().unwrap();
    if state.source.is_none() || region == state.cached {
        return None;
    }
    state.cached = region;
    Some(region)
}

pub fn region_self_checks() -> Result<(), String> {
    if server_region_profile(ServerRegion::MainlandCn).cdn_base != "https://code.kimi.com/kimi-code" {
        return Err("cn cdn".into());
    }
    if server_region_profile(ServerRegion::Global).site_base != "https://www.kimi.ai" {
        return Err("global site".into());
    }
    if parse_server_region_envelope(&json!({"data":{"region":"global"}})) != Some(ServerRegion::Global) {
        return Err("global envelope".into());
    }
    if parse_server_region_envelope(&json!({"data":{"region":"mainland-cn"}})) != Some(ServerRegion::MainlandCn) {
        return Err("cn envelope".into());
    }
    for bad in [json!(null), json!([]), json!({}), json!({"data":null}), json!({"data":{}}), json!({"data":{"region":"x"}})] {
        if parse_server_region_envelope(&bad).is_some() {
            return Err(format!("should reject {bad}"));
        }
    }
    set_server_region_source("http://user:pass@127.0.0.1:8787/v1/?x=1#h", Some("tok".into()));
    let target = server_request_target().ok_or_else(|| "target missing".to_string())?;
    if target.base_url != "http://127.0.0.1:8787/v1" {
        return Err(format!("sanitized origin: {}", target.base_url));
    }
    if target.authorization.as_deref() != Some("Bearer tok") {
        return Err("token auth".into());
    }
    update_server_region_token("next");
    if server_request_target().and_then(|t| t.authorization) != Some("Bearer next".into()) {
        return Err("token update".into());
    }
    set_server_region_source("http://user:pass@127.0.0.1:8787", None);
    let target = server_request_target().ok_or_else(|| "target missing".to_string())?;
    if !target.authorization.as_deref().unwrap_or("").starts_with("Basic ") {
        return Err("basic auth".into());
    }
    if apply_server_region_response(&json!({"data":{"region":"global"}})) != Some(ServerRegion::Global) {
        return Err("apply global".into());
    }
    if get_server_region() != ServerRegion::Global {
        return Err("cached global".into());
    }
    if apply_server_region_response(&json!({"data":{"region":"global"}})).is_some() {
        return Err("unchanged region must not re-report".into());
    }
    Ok(())
}

pub fn refresh_server_region(payload: &Value) -> Option<ServerRegion> {
    apply_server_region_response(payload)
}
