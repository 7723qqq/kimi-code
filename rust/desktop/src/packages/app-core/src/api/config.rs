//! Port of packages/app-core/src/api/config.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/app-core/src/api/config.ts";

pub fn build_rest_url(origin: &str, path: &str) -> String {
    if path.starts_with('/') {
        format!("{origin}/api/v1{path}")
    } else {
        format!("{origin}/api/v1/{path}")
    }
}

fn parse_scheme_and_rest(origin: &str) -> (String, String) {
    match origin.find("://") {
        Some(idx) => (
            origin[..idx].to_ascii_lowercase(),
            origin[idx + 3..].to_string(),
        ),
        None => ("http".to_string(), origin.to_string()),
    }
}

fn ws_url(origin: &str, path: &str) -> String {
    let (scheme, rest) = parse_scheme_and_rest(origin);
    let ws_scheme = if scheme == "https" { "wss" } else { "ws" };
    let rest = rest.trim_end_matches('/');
    format!("{ws_scheme}://{rest}{path}")
}

pub fn build_ws_url(origin: &str) -> String {
    ws_url(origin, "/api/v1/ws")
}

pub fn build_super_agent_ws_url(origin: &str) -> String {
    ws_url(origin, "/api/v1/superagent/ws")
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, build_rest_url, build_ws_url, build_super_agent_ws_url};

    #[core::prelude::v1::test]
    fn rest_and_ws_urls() {
        assert_eq!(build_rest_url("https://x", "/models"), "https://x/api/v1/models");
        assert_eq!(build_rest_url("https://x", "models"), "https://x/api/v1/models");
        assert_eq!(build_ws_url("https://x"), "wss://x/api/v1/ws");
        assert_eq!(build_ws_url("http://x/"), "ws://x/api/v1/ws");
        assert_eq!(
            build_super_agent_ws_url("http://127.0.0.1:1"),
            "ws://127.0.0.1:1/api/v1/superagent/ws"
        );
    }
}