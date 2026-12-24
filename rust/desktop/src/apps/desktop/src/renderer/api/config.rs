//! Port of apps/desktop/src/renderer/api/config.ts.
//!
//! Pure configuration helpers shared by the renderer API bootstrap. The
//! browser-global lookups (window/sessionStorage) are folded into explicit
//! parameters; their fallbacks mirror the TS implementation exactly.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::apps::desktop::src::shared::identity::{DESKTOP_PRODUCT_NAME, DESKTOP_UI_MODE};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/api/config.ts";

pub const CLIENT_ID_KEY: &str = "kimi-code.clientId";
pub const WEB_CLIENT_NAME: &str = "kimi-code-web";
pub const WEB_CLIENT_UI_MODE: &str = "web";
pub const DEFAULT_SERVER_ORIGIN: &str = "http://127.0.0.1:58627";
pub const INJECTED_ORIGIN_KEY: &str = "kimi-desktop-server-origin";
pub const EMBEDDED_SERVER_KEY: &str = "kimi-desktop-embedded-server";
pub const EMBEDDED_UI_PREFERENCES_KEY: &str = "desktop-embedded";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KimiApiConfig {
    pub server_http_url: String,
    pub client_id: String,
    pub client_name: String,
    pub client_version: String,
    pub client_ui_mode: String,
}

/// Split `scheme://host[:port][rest]` into (scheme, authority, rest).
fn split_url(raw: &str) -> Option<(String, String, String)> {
    let idx = raw.find("://")?;
    let scheme = raw[..idx].to_ascii_lowercase();
    let after = &raw[idx + 3..];
    let end = after
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(after.len());
    let authority = after[..end].to_string();
    let rest = after[end..].to_string();
    Some((scheme, authority, rest))
}

pub fn is_http_server_origin(raw: &str) -> bool {
    matches!(split_url(raw).map(|(s, _, _)| s), Some(ref s) if s == "http" || s == "https")
}

fn default_server_origin() -> String {
    DEFAULT_SERVER_ORIGIN.to_string()
}

/// Mirrors `normalizeServerOrigin`: drop a trailing `/v1`, query, hash and
/// trailing slash.
pub fn normalize_server_origin(value: Option<&str>) -> String {
    let raw = match value {
        Some(v) if !v.trim().is_empty() => v,
        _ => return normalize_server_origin(Some(&default_server_origin())),
    };
    let (scheme, authority, rest) = match split_url(raw) {
        Some(parts) => parts,
        None => return raw.trim_end_matches('/').to_string(),
    };
    let mut path = rest.split(['?', '#']).next().unwrap_or("").to_string();
    if let Some(stripped) = path.strip_suffix("/v1") {
        path = stripped.to_string();
    } else if let Some(stripped) = path.strip_suffix("/v1/") {
        path = stripped.to_string();
    }
    if path.ends_with('/') {
        path.pop();
    }
    format!("{scheme}://{authority}{path}")
}

pub fn short_origin(origin: &str) -> String {
    let without_scheme = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or(origin);
    without_scheme.trim_end_matches('/').to_string()
}

pub fn ui_preferences_server_key(connected_to_embedded: bool, server_origin: &str) -> String {
    if connected_to_embedded {
        EMBEDDED_UI_PREFERENCES_KEY.to_string()
    } else {
        normalize_server_origin(Some(server_origin))
    }
}

pub fn server_endpoint_label(direct_env: Option<&str>, injected: Option<&str>, page_origin: Option<&str>) -> String {
    if let Some(direct) = direct_env {
        if !direct.trim().is_empty() {
            return short_origin(&normalize_server_origin(Some(direct)));
        }
    }
    if let Some(origin) = injected {
        if !origin.trim().is_empty() {
            return short_origin(&normalize_server_origin(Some(origin)));
        }
    }
    short_origin(page_origin.unwrap_or(""))
}

pub fn client_id_from_stored(stored: Option<&str>) -> (String, bool) {
    match stored {
        Some(v) if !v.is_empty() => (v.to_string(), false),
        _ => (format!("web_{}", uuid_v4_string()), true),
    }
}

pub fn read_client_version(version: Option<&str>) -> String {
    match version {
        Some(v) if !v.trim().is_empty() => v.to_string(),
        _ => "0.0.0-dev".to_string(),
    }
}

/// Mirrors `readKimiApiConfig` with the desktop variant enabled.
pub fn read_kimi_api_config(
    server_origin: Option<&str>,
    stored_client_id: Option<&str>,
    client_version: Option<&str>,
    desktop_variant: bool,
) -> KimiApiConfig {
    let (client_id, _generated) = client_id_from_stored(stored_client_id);
    KimiApiConfig {
        server_http_url: normalize_server_origin(server_origin),
        client_id,
        client_name: if desktop_variant {
            DESKTOP_PRODUCT_NAME.to_string()
        } else {
            WEB_CLIENT_NAME.to_string()
        },
        client_version: read_client_version(client_version),
        client_ui_mode: if desktop_variant {
            DESKTOP_UI_MODE.to_string()
        } else {
            WEB_CLIENT_UI_MODE.to_string()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::identity::{DESKTOP_PRODUCT_NAME, DESKTOP_UI_MODE};

    #[core::prelude::v1::test]
    fn normalize_strips_v1_query_hash_and_slash() {
        assert_eq!(
            normalize_server_origin(Some("http://127.0.0.1:9000/v1/?x=1#h")),
            "http://127.0.0.1:9000"
        );
        assert_eq!(
            normalize_server_origin(Some("https://example.com/api/")),
            "https://example.com/api"
        );
    }

    #[core::prelude::v1::test]
    fn short_origin_strips_scheme() {
        assert_eq!(short_origin("https://example.com/"), "example.com");
        assert_eq!(short_origin("http://127.0.0.1:58627"), "127.0.0.1:58627");
    }

    #[core::prelude::v1::test]
    fn config_defaults_match_desktop_identity() {
        let cfg = read_kimi_api_config(None, None, None, true);
        assert_eq!(cfg.server_http_url, DEFAULT_SERVER_ORIGIN);
        assert!(cfg.client_id.starts_with("web_"));
        assert_eq!(cfg.client_name, DESKTOP_PRODUCT_NAME);
        assert_eq!(cfg.client_ui_mode, DESKTOP_UI_MODE);
        assert_eq!(cfg.client_version, "0.0.0-dev");
    }

    #[core::prelude::v1::test]
    fn http_origin_detection() {
        assert!(is_http_server_origin("https://a.b"));
        assert!(!is_http_server_origin("app://x"));
        assert!(!is_http_server_origin("nope"));
    }
}