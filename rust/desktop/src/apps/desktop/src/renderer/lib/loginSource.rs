//! Port of `apps/desktop/src/renderer/lib/loginSource.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/loginSource.ts";
pub const TS_LINES: usize = 15;

pub const TS_FUNCTIONS: &[&str] = &["withDesktopLoginSource"];
pub const DESKTOP_LOGIN_SOURCE: &str = "kimi_code_desktop";

pub fn with_desktop_login_source(url: &str, is_desktop: bool) -> String {
    if !is_desktop {
        return url.to_string();
    }
    if !url.contains("://") {
        return url.to_string();
    }
    let Some((base, rest)) = url.split_once('?') else {
        return format!("{url}?from={DESKTOP_LOGIN_SOURCE}");
    };
    let (query, fragment) = match rest.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (rest, None),
    };
    let mut params: Vec<(String, String)> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (p.to_string(), String::new()),
        })
        .collect();
    let mut replaced = false;
    for (k, v) in params.iter_mut() {
        if k == "from" {
            *v = DESKTOP_LOGIN_SOURCE.to_string();
            replaced = true;
        }
    }
    if !replaced {
        params.push(("from".into(), DESKTOP_LOGIN_SOURCE.into()));
    }
    let encoded = params
        .iter()
        .map(|(k, v)| if v.is_empty() { k.clone() } else { format!("{k}={v}") })
        .collect::<Vec<_>>()
        .join("&");
    let mut out = format!("{base}?{encoded}");
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::with_desktop_login_source;

    #[test]
    fn sets_from_param_only_on_desktop() {
        assert_eq!(with_desktop_login_source("https://x/login", false), "https://x/login");
        assert_eq!(
            with_desktop_login_source("https://x/login?a=1", true),
            "https://x/login?a=1&from=kimi_code_desktop"
        );
        assert_eq!(
            with_desktop_login_source("https://x/login?from=old#f", true),
            "https://x/login?from=kimi_code_desktop#f"
        );
        assert_eq!(with_desktop_login_source("not a url", true), "not a url");
    }
}