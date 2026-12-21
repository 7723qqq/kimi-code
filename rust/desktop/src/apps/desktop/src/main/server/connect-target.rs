//! Ported from apps/desktop/src/main/server/connect-target.ts (22 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectTarget {
    pub external: bool,
    pub origin: Option<String>,
    pub token: Option<String>,
}

impl ConnectTarget {
    pub fn embedded() -> Self {
        Self { external: false, origin: None, token: None }
    }
}

/// connect-target.ts: resolveConnectTarget
pub fn resolve_connect_target(
    server_url: Option<&str>,
    read_token: impl FnOnce() -> Option<String>,
) -> ConnectTarget {
    match server_url {
        None => ConnectTarget::embedded(),
        Some(value) if value.trim().is_empty() => ConnectTarget::embedded(),
        Some(value) => ConnectTarget {
            external: true,
            origin: Some(normalize_server_origin(value)),
            token: read_token(),
        },
    }
}

/// connect-target.ts: normalizeServerOrigin
/// `new URL(value.trim())`, pathname `/v1` or `/v1/` stripped, then a trailing
/// `/` stripped; search and hash cleared; `toString()` with a trailing `/`
/// removed.
pub fn normalize_server_origin(value: &str) -> String {
    let trimmed = value.trim();
    let mut rest = trimmed;
    if let Some(scheme_end) = rest.find("://") {
        let scheme = &rest[..scheme_end];
        rest = &rest[scheme_end + 3..];
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        let mut path = if authority_end < rest.len() { &rest[authority_end..] } else { "" };
        if let Some(idx) = path.find(['?', '#']) {
            path = &path[..idx];
        }
        let mut path = path.to_string();
        if path.ends_with("/v1") {
            path.truncate(path.len() - 3);
        } else if path.ends_with("/v1/") {
            path.truncate(path.len() - 4);
        }
        while path.ends_with('/') {
            path.pop();
        }
        if path.is_empty() {
            return format!("{scheme}://{authority}");
        }
        return format!("{scheme}://{authority}{path}");
    }
    trimmed.to_string()
}

pub fn connect_target_self_checks() -> Result<(), String> {
    if resolve_connect_target(None, || Some("t".into())).external {
        return Err("undefined url must be embedded".into());
    }
    if resolve_connect_target(Some("   "), || Some("t".into())).external {
        return Err("blank url must be embedded".into());
    }
    let target = resolve_connect_target(Some(" http://127.0.0.1:8787/v1/ "), || Some("tok".into()));
    if !target.external || target.origin.as_deref() != Some("http://127.0.0.1:8787") || target.token.as_deref() != Some("tok") {
        return Err(format!("resolve external: {target:?}"));
    }
    let cases: &[(&str, &str)] = &[
        ("http://localhost:8787", "http://localhost:8787"),
        ("http://localhost:8787/", "http://localhost:8787"),
        ("http://localhost:8787/v1", "http://localhost:8787"),
        ("http://localhost:8787/v1/", "http://localhost:8787"),
        ("https://example.test/api/v1?x=1#h", "https://example.test/api"),
        ("https://example.test/api/?x=1", "https://example.test/api"),
    ];
    for (input, want) in cases {
        let got = normalize_server_origin(input);
        if got != *want {
            return Err(format!("normalize({input}) = {got}, want {want}"));
        }
    }
    Ok(())
}
