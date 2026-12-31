//! Ported from apps/desktop/src/main/shell/external-links.ts (108 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkAction {
    Allow,
    OpenExternal,
    Deny,
}

impl LinkAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::OpenExternal => "open-external",
            Self::Deny => "deny",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRequestTarget {
    pub base_url: String,
    pub authorization: Option<String>,
}

pub fn report_external_link_failure(url: &str, error: &str) -> String {
    let message = format!("[kimi-desktop] external link open failed: {} ({error})", crate::diagnostics::log::redact_url_for_log(url));
    crate::diagnostics::log::warn(&message);
    let copy = |locale| crate::app::failure_dialog::FailureDialogCopy {
        title: crate::i18n::t(locale, "app.externalLinkOpenFailedTitle").to_string(), detail: crate::i18n::t(locale, "app.externalLinkOpenFailedMessage").to_string(),
        ok: crate::i18n::t(locale, "app.externalLinkOpenFailedOk").to_string(), copy_link: Some(crate::i18n::t(locale, "app.externalLinkOpenFailedCopy").to_string()),
    };
    crate::app::failure_dialog::show_failure_feedback(&crate::app::failure_dialog::DesktopFailureDialogHost::default(), "external-link", &copy(Locale::Zh), &copy(Locale::En), Some(url));
    message
}

pub(crate) fn validate_external_url(raw: &str) -> Result<(), String> {
    if raw.is_empty() || raw.len() > 131_072 || raw.chars().any(|character| character.is_control()) {
        return Err("Invalid external URL".into());
    }
    if !is_http_url(raw) { return Err("openExternal only allows http(s) URLs".into()); }
    let url = url::Url::parse(raw).map_err(|error| format!("Invalid external URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() { return Err("openExternal only allows http(s) URLs".into()); }
    Ok(())
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let result = validate_external_url(url).and_then(|()| {
        if crate::release::pr_preview_launcher::child_session().is_some() {
            crate::release::pr_preview_launcher::request_open_external(url)
        } else { open_external_url_unsupervised(url) }
    });
    if let Err(error) = &result { report_external_link_failure(url, error); }
    result
}

pub(crate) fn open_external_url_unsupervised(url: &str) -> Result<(), String> {
    validate_external_url(url)?;
    crate::system::open_in::open_external_uri(url)
}

fn open_external_and_report(
    url: &str,
    open_external: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Option<String> {
    open_external(url)
        .err()
        .map(|error| report_external_link_failure(url, &error))
}

pub fn install_external_link_guard(
    current_url: &str,
    target_url: &str,
    window_open: bool,
    server_target: Option<&ServerRequestTarget>,
    open_external: &mut dyn FnMut(&str) -> Result<(), String>,
) -> LinkAction {
    let action = if window_open {
        decide_window_open(target_url)
    } else {
        decide_navigation(current_url, target_url)
    };
    if action == LinkAction::OpenExternal {
        let is_server_download = server_target
            .is_some_and(|target| is_server_api_url(target_url, &target.base_url));
        if !is_server_download {
            let _ = open_external_and_report(target_url, open_external);
        }
    }
    action
}

/// external-links.ts: isHttpUrl
pub fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// external-links.ts: originOf — scheme://host[:port], lowercased.
pub fn origin_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok().map(|url| url.origin().ascii_serialization())
}

/// external-links.ts: isServerApiUrl — same origin and a pathname under
/// `<basePath>/api/`.
pub fn is_server_api_url(url: &str, server_base_url: &str) -> bool {
    let (Some(target_origin), Some(base_origin)) = (origin_of(url), origin_of(server_base_url)) else {
        return false;
    };
    if target_origin != base_origin {
        return false;
    }
    let target_path = url_path(url);
    let base_path = url_path(server_base_url);
    let base_path = base_path.trim_end_matches('/');
    target_path.starts_with(&format!("{base_path}/api/"))
}

fn url_path(url: &str) -> String {
    url::Url::parse(url).map(|url| url.path().to_string()).unwrap_or_default()
}

/// external-links.ts: decideWindowOpen
pub fn decide_window_open(url: &str) -> LinkAction {
    if url.is_empty() || url == "about:blank" {
        return LinkAction::Allow;
    }
    if is_http_url(url) {
        return LinkAction::OpenExternal;
    }
    LinkAction::Deny
}

/// external-links.ts: decideNavigation
pub fn decide_navigation(current_url: &str, target_url: &str) -> LinkAction {
    if target_url.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:")) {
        return LinkAction::Deny;
    }
    if is_http_url(target_url) && origin_of(target_url) != origin_of(current_url) {
        return LinkAction::OpenExternal;
    }
    LinkAction::Allow
}

pub fn external_links_self_checks() -> Result<(), String> {
    if !is_http_url("https://a.test/x") || !is_http_url("http://a.test") || is_http_url("file:///x") {
        return Err("is_http_url".into());
    }
    if decide_window_open("") != LinkAction::Allow || decide_window_open("about:blank") != LinkAction::Allow {
        return Err("window open allow".into());
    }
    if decide_window_open("https://a.test") != LinkAction::OpenExternal {
        return Err("window open external".into());
    }
    if decide_window_open("kimi-code://x") != LinkAction::Deny {
        return Err("window open deny".into());
    }
    if decide_navigation("https://a.test/app", "file:///etc/passwd") != LinkAction::Deny {
        return Err("navigation file deny".into());
    }
    if decide_navigation("https://a.test/app", "https://b.test/x") != LinkAction::OpenExternal {
        return Err("navigation cross origin".into());
    }
    if decide_navigation("https://a.test/app", "https://a.test/other") != LinkAction::Allow {
        return Err("navigation same origin".into());
    }
    if !is_server_api_url("http://127.0.0.1:8787/api/v1/sessions", "http://127.0.0.1:8787") {
        return Err("server api url".into());
    }
    if is_server_api_url("http://127.0.0.1:8787/v1/sessions", "http://127.0.0.1:8787") {
        return Err("non api path".into());
    }
    if is_server_api_url("http://127.0.0.1:9999/api/v1/sessions", "http://127.0.0.1:8787") {
        return Err("cross origin api".into());
    }
    if !is_server_api_url("http://127.0.0.1:8787/base/api/v1/x", "http://127.0.0.1:8787/base/") {
        return Err("base path".into());
    }
    if origin_of("not a url").is_some() {
        return Err("origin of invalid".into());
    }
    Ok(())
}
