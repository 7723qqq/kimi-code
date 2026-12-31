//! Ported from apps/desktop/src/main/app/deep-link.ts (191 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::release::release_channel::{is_canary_channel_enabled, is_canary_display, is_canary_version, is_preview_version};
use std::collections::HashMap;

pub const DEEP_LINK_SCHEME: &str = "kimi-code";
pub const CANARY_DEEP_LINK_SCHEME: &str = "kimi-code-canary";

const SESSION_ID_MAX: usize = 128;
const PR_MAX: u64 = 999_999_999;

pub const KNOWN_SETTINGS_TABS: [&str; 15] = [
    "general",
    "account",
    "agent",
    "mcp",
    "providers",
    "hosts",
    "remoteControl",
    "browser",
    "worktrees",
    "plugins",
    "superagent",
    "shortcuts",
    "advanced",
    "lab",
    "archived",
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedUrl {
    pub scheme: String,
    pub username: String,
    pub password: String,
    pub host: String,
    pub path: String,
    pub search: String,
    pub hash: String,
}

impl ParsedUrl {
    pub fn parse(raw: &str) -> Option<Self> {
        let (scheme, rest) = raw.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme.is_empty() {
            return None;
        }
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        let (userinfo, host_port) = match authority.rsplit_once('@') {
            Some((userinfo, host)) => (Some(userinfo), host),
            None => (None, authority),
        };
        let (username, password) = match userinfo {
            Some(userinfo) => match userinfo.split_once(':') {
                Some((user, password)) => (user.to_string(), password.to_string()),
                None => (userinfo.to_string(), String::new()),
            },
            None => (String::new(), String::new()),
        };
        if host_port.is_empty() {
            return None;
        }
        let mut tail = if authority_end < rest.len() { &rest[authority_end..] } else { "" };
        let hash = match tail.find('#') {
            Some(idx) => {
                let hash = tail[idx + 1..].to_string();
                tail = &tail[..idx];
                hash
            }
            None => String::new(),
        };
        let search = match tail.find('?') {
            Some(idx) => {
                let search = tail[idx + 1..].to_string();
                tail = &tail[..idx];
                search
            }
            None => String::new(),
        };
        Some(Self {
            scheme,
            username,
            password,
            host: host_port.to_ascii_lowercase(),
            path: tail.to_string(),
            search,
            hash,
        })
    }

    pub fn search_params(&self) -> HashMap<String, Vec<String>> {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for pair in self.search.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (key, value),
                None => (pair, ""),
            };
            map.entry(percent_decode(&key.replace('+', " ")))
                .or_default()
                .push(percent_decode(&value.replace('+', " ")));
        }
        map
    }

    fn has_credentials(&self) -> bool {
        !self.username.is_empty() || !self.password.is_empty()
    }
}

fn is_session_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= SESSION_ID_MAX
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_pr_number(value: &str) -> bool {
    if value.is_empty() || value.len() > 9 || !value.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    !value.starts_with('0') && value.parse::<u64>().map(|n| n <= PR_MAX).unwrap_or(false)
}

fn deep_link_session_id(parsed: &ParsedUrl) -> Option<String> {
    if !parsed.search.is_empty() || !parsed.hash.is_empty() || parsed.has_credentials() {
        return None;
    }
    let rest = parsed.path.strip_prefix('/')?;
    if rest.contains('/') {
        return None;
    }
    if is_session_id(rest) {
        Some(rest.to_string())
    } else {
        None
    }
}

fn deep_link_settings_tab(parsed: &ParsedUrl) -> Option<String> {
    if !parsed.search.is_empty() || !parsed.hash.is_empty() || parsed.has_credentials() {
        return None;
    }
    let host = parsed.host.to_ascii_lowercase();
    if host == "plugins" {
        return if parsed.path.is_empty() || parsed.path == "/" {
            Some("plugins".into())
        } else {
            None
        };
    }
    if host == "settings" {
        let rest = parsed.path.strip_prefix('/')?;
        if rest.is_empty() || rest.contains('/') {
            return None;
        }
        if !rest.chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        return if KNOWN_SETTINGS_TABS.contains(&rest) {
            Some(rest.to_string())
        } else {
            None
        };
    }
    None
}

fn deep_link_pr_preview_number(parsed: &ParsedUrl) -> Option<u64> {
    if parsed.host.to_ascii_lowercase() != "pr-preview" || parsed.has_credentials() || !parsed.hash.is_empty() {
        return None;
    }
    if parsed.search.is_empty() {
        let rest = parsed.path.strip_prefix('/')?;
        return if is_pr_number(rest) { rest.parse().ok() } else { None };
    }
    if !parsed.path.is_empty() && parsed.path != "/" {
        return None;
    }
    let params = parsed.search_params();
    if params.len() != 1 {
        return None;
    }
    let values = params.get("pr")?;
    if values.len() != 1 || !is_pr_number(&values[0]) {
        return None;
    }
    values[0].parse().ok()
}

/// deep-link.ts: isKnownDeepLink
pub fn is_known_deep_link(
    url: &str,
    version: &str,
    is_packaged: bool,
    e2e_mode: bool,
) -> bool {
    let Some(parsed) = ParsedUrl::parse(url) else {
        return false;
    };
    if parsed.scheme == CANARY_DEEP_LINK_SCHEME {
        let allowed = !e2e_mode
            && !is_preview_version(version)
            && is_canary_channel_enabled(version, is_packaged);
        return allowed && deep_link_pr_preview_number(&parsed).is_some();
    }
    if parsed.scheme != DEEP_LINK_SCHEME {
        return false;
    }
    if is_canary_version(version) || is_preview_version(version) {
        return false;
    }
    let host = parsed.host.to_ascii_lowercase();
    if host == "sessions" {
        return deep_link_session_id(&parsed).is_some();
    }
    if deep_link_settings_tab(&parsed).is_some() {
        return true;
    }
    if host == "open" {
        let params = parsed.search_params();
        let Some(roots) = params.get("root") else {
            return false;
        };
        let root = &roots[0];
        let root_ok = !root.is_empty()
            && !root.contains('\0')
            && (root.starts_with('/') || root.contains(":\\"))
            && roots.len() == 1;
        let new_ok = match params.get("new") {
            None => true,
            Some(values) => values.len() == 1 && values[0] == "1",
        };
        return root_ok
            && new_ok
            && (parsed.path.is_empty() || parsed.path == "/")
            && parsed.hash.is_empty()
            && !parsed.has_credentials();
    }
    host == "auth" && parsed.path == "/success" && parsed.search.is_empty() && parsed.hash.is_empty()
}

/// deep-link.ts: extractDeepLink
pub fn extract_deep_link(argv: &[String]) -> Option<String> {
    argv.iter()
        .find(|arg| {
            let lower = arg.to_ascii_lowercase();
            lower.starts_with("kimi-code://") || lower.starts_with("kimi-code-canary://")
        })
        .cloned()
}

/// deep-link.ts: activeProtocolScheme
pub fn active_protocol_scheme(version: &str, is_packaged: bool, platform: &str, e2e_mode: bool) -> Option<&'static str> {
    if e2e_mode {
        return None;
    }
    if is_preview_version(version) {
        return None;
    }
    if !is_packaged && platform == "darwin" {
        return None;
    }
    if is_canary_display(version, is_packaged) {
        Some(CANARY_DEEP_LINK_SCHEME)
    } else {
        Some(DEEP_LINK_SCHEME)
    }
}

/// deep-link.ts: the action a known link maps to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLinkRoute {
    PrPreview(u64),
    Settings(String),
    Session(String),
    Workspace(String),
    Auth,
}

/// deep-link.ts: handleDeepLink dispatch (the unknown case returns None).
pub fn deep_link_action(url: &str, version: &str, is_packaged: bool, e2e_mode: bool) -> Option<DeepLinkRoute> {
    if !is_known_deep_link(url, version, is_packaged, e2e_mode) {
        return None;
    }
    let parsed = ParsedUrl::parse(url)?;
    if parsed.scheme == CANARY_DEEP_LINK_SCHEME {
        return deep_link_pr_preview_number(&parsed).map(DeepLinkRoute::PrPreview);
    }
    if let Some(tab) = deep_link_settings_tab(&parsed) {
        return Some(DeepLinkRoute::Settings(tab));
    }
    let host = parsed.host.to_ascii_lowercase();
    if host == "sessions" {
        return deep_link_session_id(&parsed).map(DeepLinkRoute::Session);
    }
    if host == "open" {
        return parsed.search_params().get("root").and_then(|v| v.first()).cloned().map(DeepLinkRoute::Workspace);
    }
    Some(DeepLinkRoute::Auth)
}

pub fn stable_deep_link_allowed(version: &str) -> bool {
    !is_canary_version(version) && !is_preview_version(version)
}

pub fn canary_deep_link_allowed(version: &str, is_packaged: bool, e2e_mode: bool) -> bool {
    !e2e_mode && !is_preview_version(version) && is_canary_channel_enabled(version, is_packaged)
}

pub fn deep_link_scheme_available(
    version: &str,
    is_packaged: bool,
    platform: &str,
    e2e_mode: bool,
) -> bool {
    active_protocol_scheme(version, is_packaged, platform, e2e_mode) == Some(DEEP_LINK_SCHEME)
}

pub fn register_deep_link_scheme(
    version: &str,
    is_packaged: bool,
    platform: &str,
    e2e_mode: bool,
) -> Option<&'static str> {
    let scheme = active_protocol_scheme(version, is_packaged, platform, e2e_mode)?;
    if platform == "darwin" || (platform != "win32" && is_packaged) {
        return None;
    }
    Some(scheme)
}

pub fn handle_deep_link(
    url: &str,
    version: &str,
    is_packaged: bool,
    e2e_mode: bool,
) -> Option<DeepLinkRoute> {
    deep_link_action(url, version, is_packaged, e2e_mode)
}

pub fn deep_link_self_checks() -> Result<(), String> {
    let stable = "1.2.3";
    if !is_known_deep_link("kimi-code://sessions/abc-123", stable, true, false) {
        return Err("session".into());
    }
    for bad in [
        "kimi-code://sessions/",
        "kimi-code://sessions/abc/def",
        "kimi-code://sessions/abc?x=1",
        "kimi-code://sessions/abc#h",
        "kimi-code://sessions/abc%20",
        "kimi-code://other/abc",
        "kimi-code://settings/nope",
        "kimi-code://settings/general?x=1",
        "kimi-code://pr-preview/1",
        "not a link",
    ] {
        if is_known_deep_link(bad, stable, true, false) {
            return Err(format!("should reject {bad}"));
        }
    }
    if !is_known_deep_link("kimi-code://settings/general", stable, true, false) {
        return Err("settings".into());
    }
    if !is_known_deep_link("kimi-code://plugins", stable, true, false) {
        return Err("plugins".into());
    }
    if !is_known_deep_link("kimi-code://open?root=C%3A%5Cwork", stable, true, false) {
        return Err("open workspace".into());
    }
    if is_known_deep_link("kimi-code://open?root=relative", stable, true, false) {
        return Err("relative root".into());
    }
    if is_known_deep_link("kimi-code://open?root=C%3A%5Cwork&new=2", stable, true, false) {
        return Err("bad new flag".into());
    }
    if !is_known_deep_link("kimi-code://open?root=C%3A%5Cwork&new=1", stable, true, false) {
        return Err("new flag".into());
    }
    if !is_known_deep_link("kimi-code://auth/success", stable, true, false) {
        return Err("auth".into());
    }
    if is_known_deep_link("kimi-code://auth/other", stable, true, false) {
        return Err("auth path".into());
    }
    if is_known_deep_link("kimi-code://sessions/abc", "1.2.3-canary.1", true, false) {
        return Err("canary must reject stable links".into());
    }
    if !is_known_deep_link("kimi-code-canary://pr-preview/42", "1.2.3-canary.1", true, false) {
        return Err("canary pr".into());
    }
    if is_known_deep_link("kimi-code-canary://pr-preview/42", "1.2.3-canary.1", true, true) {
        return Err("e2e disables canary".into());
    }
    if !is_known_deep_link("kimi-code-canary://pr-preview?pr=42", "1.2.3-canary.1", true, false) {
        return Err("canary pr query".into());
    }
    if is_known_deep_link("kimi-code-canary://pr-preview?pr=0", "1.2.3-canary.1", true, false) {
        return Err("pr zero".into());
    }
    if is_known_deep_link("kimi-code-canary://pr-preview?pr=42&pr=43", "1.2.3-canary.1", true, false) {
        return Err("duplicate pr".into());
    }
    if extract_deep_link(&["--x".into(), "KIMI-CODE://sessions/a".into()]).as_deref() != Some("KIMI-CODE://sessions/a") {
        return Err("extract".into());
    }
    if extract_deep_link(&["--x".into()]).is_some() {
        return Err("extract none".into());
    }
    if active_protocol_scheme("1.2.3", true, "win32", false) != Some(DEEP_LINK_SCHEME) {
        return Err("stable scheme".into());
    }
    if active_protocol_scheme("1.2.3-canary.1", true, "win32", false) != Some(CANARY_DEEP_LINK_SCHEME) {
        return Err("canary scheme".into());
    }
    if active_protocol_scheme("1.2.3-preview.1", true, "win32", false).is_some() {
        return Err("preview scheme".into());
    }
    if active_protocol_scheme("1.2.3", false, "darwin", false).is_some() {
        return Err("dev darwin".into());
    }
    if deep_link_action("kimi-code://sessions/abc", stable, true, false) != Some(DeepLinkRoute::Session("abc".into())) {
        return Err("session action".into());
    }
    if deep_link_action("kimi-code://settings/agent", stable, true, false) != Some(DeepLinkRoute::Settings("agent".into())) {
        return Err("settings action".into());
    }
    if deep_link_action("kimi-code://open?root=C%3A%5Cw", stable, true, false) != Some(DeepLinkRoute::Workspace("C:\\w".into())) {
        return Err("workspace action".into());
    }
    if deep_link_action("kimi-code://auth/success", stable, true, false) != Some(DeepLinkRoute::Auth) {
        return Err("auth action".into());
    }
    if deep_link_action("kimi-code-canary://pr-preview/7", "1.2.3-canary.1", true, false) != Some(DeepLinkRoute::PrPreview(7)) {
        return Err("pr action".into());
    }
    if deep_link_action("kimi-code://nope", stable, true, false).is_some() {
        return Err("unknown action".into());
    }
    Ok(())
}

pub fn deep_link_pending_slot() -> &'static std::sync::Mutex<Option<String>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn launch_pending_slot() -> &'static std::sync::Mutex<Option<(bool, Option<String>)>> {
    static SLOT: std::sync::OnceLock<std::sync::Mutex<Option<(bool, Option<String>)>>> =
        std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn parse_launch_args(argv: &[String]) -> (bool, Option<String>) {
    let mut new_chat = false;
    let mut workspace: Option<String> = None;
    for arg in argv {
        if arg == "--new-chat" {
            new_chat = true;
        } else if let Some(mut value) = arg.strip_prefix("--workspace=") {
            if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
                value = &value[1..value.len() - 1];
            }
            if !value.is_empty() {
                workspace = Some(value.to_string());
            }
        }
    }
    (new_chat, workspace)
}

pub fn parse_deep_link(raw: &str) -> Option<DeepLinkAction> {
    let scheme_ok = raw
        .get(..12)
        .map(|prefix| prefix.eq_ignore_ascii_case("kimi-code://"))
        .unwrap_or(false);
    if !scheme_ok {
        return None;
    }
    let rest = &raw[12..];
    if rest.contains('#') {
        return None;
    }
    let (authority, after) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let (path, query) = match after.find('?') {
        Some(idx) => (&after[..idx], Some(&after[idx + 1..])),
        None => (after, None),
    };
    let (host, has_userinfo) = match authority.rfind('@') {
        Some(at) => (&authority[at + 1..], !authority[..at].is_empty()),
        None => (authority, false),
    };
    if path.contains('@') {
        return None;
    }
    let lowered = host.to_lowercase();
    if has_userinfo && lowered != "auth" {
        return None;
    }
    match lowered.as_str() {
        "sessions" => {
            if query.is_some() {
                return None;
            }
            let id = path.strip_prefix('/')?;
            if id.is_empty()
                || id.len() > 128
                || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return None;
            }
            Some(DeepLinkAction::OpenSession(id.to_string()))
        }
        "settings" => {
            if query.is_some() {
                return None;
            }
            let tab = path.strip_prefix('/')?;
            if tab.is_empty() || !tab.chars().all(|c| c.is_ascii_alphabetic()) {
                return None;
            }
            const KNOWN: [&str; 15] = [
                "general",
                "account",
                "agent",
                "mcp",
                "providers",
                "hosts",
                "remoteControl",
                "browser",
                "worktrees",
                "plugins",
                "superagent",
                "shortcuts",
                "advanced",
                "lab",
                "archived",
            ];
            if KNOWN.contains(&tab) {
                Some(DeepLinkAction::OpenSettings(tab.to_string()))
            } else {
                None
            }
        }
        "plugins" => {
            if query.is_none() && (path.is_empty() || path == "/") {
                Some(DeepLinkAction::OpenSettings("plugins".to_string()))
            } else {
                None
            }
        }
        "open" => {
            if !(path.is_empty() || path == "/") {
                return None;
            }
            let query = query?;
            let mut root: Option<String> = None;
            let mut new_flag: Option<String> = None;
            let mut root_count = 0;
            for pair in query.split('&') {
                let mut kv = pair.splitn(2, '=');
                let k = kv.next().unwrap_or("");
                let v = kv.next().unwrap_or("");
                let decoded = percent_decode(&v.replace('+', " "));
                match k {
                    "root" => {
                        root_count += 1;
                        root = Some(decoded);
                    }
                    "new" => new_flag = Some(decoded),
                    _ => {}
                }
            }
            if root_count != 1 {
                return None;
            }
            if let Some(n) = &new_flag {
                if n != "1" {
                    return None;
                }
            }
            let root = root?;
            let is_abs = root.starts_with('/')
                || root.starts_with('\\')
                || (root.len() >= 3
                    && root.as_bytes()[1] == b':'
                    && (root.as_bytes()[2] == b'\\' || root.as_bytes()[2] == b'/'));
            if !is_abs || root.contains('\0') {
                return None;
            }
            Some(DeepLinkAction::OpenWorkspace(root))
        }
        "auth" => {
            if path == "/success" && query.is_none() {
                Some(DeepLinkAction::AuthSuccess)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub enum DeepLinkAction {
    OpenSession(String),
    OpenSettings(String),
    OpenWorkspace(String),
    AuthSuccess,
}
