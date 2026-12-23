//! Port of `packages/app-composer/src/features/link/url.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::model::link_codec::escape_link_text;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/link/url.ts";
pub const TS_LINES: usize = 167;

pub const LINK_SITE_KINDS: &[&str] = &[
    "kimi",
    "github",
    "gitlab",
    "jira",
    "notion",
    "figma",
    "stackoverflow",
    "huggingface",
    "npm",
    "docker",
    "vercel",
    "x",
    "youtube",
    "reddit",
    "medium",
    "zhihu",
    "bilibili",
    "weibo",
    "google",
    "slack",
    "discord",
];

pub fn is_link_kind(value: Option<&str>) -> bool {
    match value {
        Some(kind) => kind == "web" || LINK_SITE_KINDS.contains(&kind),
        None => false,
    }
}

const SITE_HOSTS: &[(&str, &[&str])] = &[
    ("kimi", &["kimi.com", "kimi.ai", "moonshot.cn", "moonshot.ai"]),
    ("github", &["github.com", "githubusercontent.com", "github.dev"]),
    ("gitlab", &["gitlab.com"]),
    ("jira", &["atlassian.net", "jira.com"]),
    ("notion", &["notion.so", "notion.site"]),
    ("figma", &["figma.com"]),
    ("stackoverflow", &["stackoverflow.com"]),
    ("huggingface", &["huggingface.co", "hf.co"]),
    ("npm", &["npmjs.com"]),
    ("docker", &["docker.com", "docker.io"]),
    ("vercel", &["vercel.com", "vercel.app"]),
    ("x", &["x.com", "twitter.com", "t.co"]),
    ("youtube", &["youtube.com", "youtu.be"]),
    ("reddit", &["reddit.com", "redd.it"]),
    ("medium", &["medium.com"]),
    ("zhihu", &["zhihu.com"]),
    ("bilibili", &["bilibili.com", "b23.tv"]),
    ("weibo", &["weibo.com", "weibo.cn", "t.cn"]),
    ("slack", &["slack.com"]),
    ("discord", &["discord.com", "discord.gg"]),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkAttrs {
    pub href: String,
    pub label: String,
    pub kind: String,
    pub custom_label: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitHubReference {
    pub r#type: String,
    pub number: String,
}

pub const MAX_LINK_HREF_LENGTH: usize = 8192;
pub const MAX_LINK_LABEL_LENGTH: usize = 512;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedHttpUrl {
    pub href: String,
    pub protocol: String,
    pub username: String,
    pub password: String,
    pub hostname: String,
    pub port: String,
    pub pathname: String,
    pub search: String,
    pub hash: String,
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn is_google_host(host: &str) -> bool {
    let bytes = host.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        if let Some(rest) = host[start..].strip_prefix("google.") {
            if !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'.')
            {
                return true;
            }
        }
        match host[start..].find('.') {
            Some(dot) => start += dot + 1,
            None => break,
        }
    }
    false
}

pub fn bound_link_label(label: &str) -> String {
    let units: Vec<u16> = label.encode_utf16().collect();
    if units.len() <= MAX_LINK_LABEL_LENGTH {
        return label.to_string();
    }
    let budget = MAX_LINK_LABEL_LENGTH - 1;
    let code = units[budget - 1];
    let end = if (0xd800..=0xdbff).contains(&code) { budget - 1 } else { budget };
    let mut taken = String::new();
    let mut count = 0usize;
    for ch in label.chars() {
        let width = ch.len_utf16();
        if count + width > end {
            break;
        }
        count += width;
        taken.push(ch);
    }
    format!("{taken}…")
}

/// Parses an absolute http(s) URL, rejecting empty/oversized/whitespace input
/// and URLs carrying userinfo, mirroring `new URL()` + the protocol checks.
pub fn parse_http_url(raw: &str) -> Option<ParsedHttpUrl> {
    if raw.is_empty() || raw.encode_utf16().count() > MAX_LINK_HREF_LENGTH {
        return None;
    }
    if raw.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let protocol = if lower.starts_with("http://") {
        "http:"
    } else if lower.starts_with("https://") {
        "https:"
    } else {
        return None;
    };
    let rest = &raw[protocol.len() + 2..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(at) => (&authority[..at], &authority[at + 1..]),
        None => ("", authority),
    };
    let (username, password) = match userinfo.split_once(':') {
        Some((u, p)) => (u.to_string(), p.to_string()),
        None => (userinfo.to_string(), String::new()),
    };
    if !username.is_empty() || !password.is_empty() {
        return None;
    }
    let (hostname, port) = if hostport.starts_with('[') {
        let end = hostport.find(']')?;
        let host = hostport[..=end].to_ascii_lowercase();
        let rest_port = &hostport[end + 1..];
        let port = if rest_port.is_empty() {
            String::new()
        } else {
            let p = rest_port.strip_prefix(':')?;
            if !p.is_empty()
                && (!p.bytes().all(|b| b.is_ascii_digit())
                    || p.parse::<u32>().map_or(true, |n| n > 65535))
            {
                return None;
            }
            p.to_string()
        };
        (host, port)
    } else {
        match hostport.rfind(':') {
            Some(idx) if !hostport[idx + 1..].contains(':') => {
                let p = &hostport[idx + 1..];
                if !p.is_empty()
                    && (!p.bytes().all(|b| b.is_ascii_digit())
                        || p.parse::<u32>().map_or(true, |n| n > 65535))
                {
                    return None;
                }
                (hostport[..idx].to_ascii_lowercase(), p.to_string())
            }
            _ => (hostport.to_ascii_lowercase(), String::new()),
        }
    };
    if hostname.is_empty() {
        return None;
    }
    let port = if (protocol == "http:" && port == "80") || (protocol == "https:" && port == "443") {
        String::new()
    } else {
        port
    };
    let tail = &rest[authority_end..];
    let hash_at = tail.find('#');
    let (before_hash, hash) = match hash_at {
        Some(i) => (&tail[..i], tail[i..].to_string()),
        None => (tail, String::new()),
    };
    let search_at = before_hash.find('?');
    let (pathname, search) = match search_at {
        Some(i) => (before_hash[..i].to_string(), before_hash[i..].to_string()),
        None => (before_hash.to_string(), String::new()),
    };
    Some(ParsedHttpUrl {
        href: raw.to_string(),
        protocol: protocol.to_string(),
        username,
        password,
        hostname,
        port,
        pathname: if pathname.is_empty() { "/".to_string() } else { pathname },
        search,
        hash,
    })
}

pub fn parse_single_http_url(raw: &str) -> Option<ParsedHttpUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    parse_http_url(trimmed)
}

pub fn parse_github_reference(url: &ParsedHttpUrl) -> Option<GitHubReference> {
    if url.hostname != "github.com" && url.hostname != "www.github.com" {
        return None;
    }
    let path = url.pathname.strip_prefix('/')?;
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 {
        return None;
    }
    let section = parts[2];
    if section != "pull" && section != "issues" {
        return None;
    }
    let number = parts[3];
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(GitHubReference {
        r#type: if section == "pull" { "pull".to_string() } else { "issue".to_string() },
        number: number.to_string(),
    })
}

pub fn link_kind_for_url(url: &ParsedHttpUrl) -> String {
    let host = url.hostname.to_ascii_lowercase();
    for (kind, domains) in SITE_HOSTS {
        if domains.iter().any(|domain| host_matches(&host, domain)) {
            return (*kind).to_string();
        }
    }
    if is_google_host(&host) { "google".to_string() } else { "web".to_string() }
}

pub fn fallback_link_label(href: &str, url: &ParsedHttpUrl) -> String {
    match parse_github_reference(url) {
        Some(gh) => format!("#{}", gh.number),
        None => href.to_string(),
    }
}

pub fn create_link_attrs(href: &str, label: Option<&str>) -> Option<LinkAttrs> {
    let url = parse_http_url(href)?;
    let custom = label.is_some_and(|value| !value.trim().is_empty());
    let raw_label = if custom {
        label.unwrap().trim().to_string()
    } else {
        fallback_link_label(href, &url)
    };
    Some(LinkAttrs {
        href: href.to_string(),
        label: bound_link_label(&raw_label),
        kind: link_kind_for_url(&url),
        custom_label: if custom { Some(true) } else { None },
    })
}

pub fn unescape_http_link_dest(raw_dest: &str, angle: bool) -> Option<String> {
    let dest = if angle {
        unescape_backslash_before(raw_dest, |ch| matches!(ch, '\\' | '<' | '>'))
    } else {
        unescape_backslash_before(raw_dest, |ch| matches!(ch, '\\' | '(' | ')'))
    };
    parse_http_url(&dest).map(|_| dest)
}

fn unescape_backslash_before(value: &str, target: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(&next) = chars.peek() {
                if target(next) {
                    out.push(next);
                    chars.next();
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out
}

fn escape_http_link_dest(href: &str) -> String {
    if href.chars().any(char::is_whitespace) {
        let mut escaped = String::new();
        for ch in href.chars() {
            if matches!(ch, '\\' | '<' | '>') {
                escaped.push('\\');
            }
            escaped.push(ch);
        }
        format!("<{escaped}>")
    } else {
        unescape_backslash_before_keep(href, |ch| matches!(ch, '\\' | '(' | ')'))
    }
}

fn unescape_backslash_before_keep(value: &str, target: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if target(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub fn serialize_link(attrs: &LinkAttrs) -> String {
    format!("[{}]({})", escape_link_text(&attrs.label), escape_http_link_dest(&attrs.href))
}

pub fn clean_github_page_title(raw: &str) -> String {
    let mut out = strip_suffix_ws(raw, "· GitHub");
    out = strip_github_byline(&out);
    out = strip_github_pr_suffix(&out);
    out.trim().to_string()
}

fn strip_suffix_ws(value: &str, suffix: &str) -> String {
    let trimmed_end = value.trim_end();
    if let Some(prefix) = trimmed_end.strip_suffix(suffix) {
        prefix.to_string()
    } else {
        trimmed_end.to_string()
    }
}

fn collapse_ws(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn match_github_pr_or_issue_tail(tail: &str) -> bool {
    let lower = tail.to_ascii_lowercase();
    let after_kind = if let Some(rest) = lower.strip_prefix("pull request") {
        rest
    } else if let Some(rest) = lower.strip_prefix("issue") {
        rest
    } else {
        return false;
    };
    let trimmed_after_kind = after_kind.trim_start();
    if trimmed_after_kind.len() == after_kind.len() {
        return false;
    }
    let Some(after_hash) = trimmed_after_kind.strip_prefix('#') else {
        return false;
    };
    let digits = after_hash
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits == 0 {
        return false;
    }
    let after_digits = after_hash[digits..].trim_start();
    let Some(after_dot) = after_digits.strip_prefix('·') else {
        return false;
    };
    let repo = after_dot.trim_start();
    !repo.is_empty() && !repo.contains('·')
}

fn strip_github_byline(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    let mut search = 0;
    while let Some(rel) = lower[search..].find("by") {
        let idx = search + rel;
        search = idx + 2;
        let before = &value[..idx];
        if before.is_empty() || !before.chars().last().is_some_and(char::is_whitespace) {
            continue;
        }
        let after_by = &value[idx + 2..];
        let after_ws = after_by.trim_start();
        if after_ws.len() == after_by.len() {
            continue;
        }
        let author_len = after_ws
            .chars()
            .take_while(|ch| !ch.is_whitespace() && *ch != '·')
            .map(char::len_utf8)
            .sum::<usize>();
        if author_len == 0 {
            continue;
        }
        let after_author = after_ws[author_len..].trim_start();
        let Some(after_dot) = after_author.strip_prefix('·') else {
            continue;
        };
        if match_github_pr_or_issue_tail(after_dot.trim_start()) {
            return before.trim_end().to_string();
        }
    }
    value.to_string()
}

fn strip_github_pr_suffix(value: &str) -> String {
    let mut search = 0;
    while let Some(rel) = value[search..].find('·') {
        let idx = search + rel;
        let after_dot = value[idx + '·'.len_utf8()..].trim_start();
        if match_github_pr_or_issue_tail(after_dot) {
            return value[..idx].trim_end().to_string();
        }
        search = idx + '·'.len_utf8();
    }
    value.to_string()
}

pub fn format_resolved_link_label(href: &str, raw_title: Option<&str>) -> Option<String> {
    let title = raw_title.map(collapse_ws).unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let url = parse_http_url(href)?;
    let Some(gh) = parse_github_reference(&url) else {
        return Some(bound_link_label(&title));
    };
    let cleaned = clean_github_page_title(&title);
    if cleaned.is_empty() || cleaned == format!("#{}", gh.number) {
        return None;
    }
    Some(bound_link_label(&format!("#{} {}", gh.number, cleaned)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_http_urls_and_rejects_bad_shapes() {
        let url = parse_http_url("https://example.com/a?b=1#c").unwrap();
        assert_eq!(url.protocol, "https:");
        assert_eq!(url.hostname, "example.com");
        assert_eq!(url.pathname, "/a");
        assert_eq!(url.search, "?b=1");
        assert_eq!(url.hash, "#c");
        assert_eq!(parse_http_url("http://example.com").unwrap().pathname, "/");
        assert!(parse_http_url("mailto:a@b.com").is_none());
        assert!(parse_http_url("https://user:pw@example.com").is_none());
        assert!(parse_http_url("https://exa mple.com").is_none());
        assert!(parse_http_url("").is_none());
        assert_eq!(parse_single_http_url("  https://a.com  ").unwrap().hostname, "a.com");
        assert!(parse_single_http_url("   ").is_none());
    }

    #[core::prelude::v1::test]
    fn classifies_link_kinds_and_builds_attrs() {
        assert_eq!(link_kind_for_url(&parse_http_url("https://docs.github.com/x").unwrap()), "github");
        assert_eq!(link_kind_for_url(&parse_http_url("https://www.google.co.uk/").unwrap()), "google");
        assert_eq!(link_kind_for_url(&parse_http_url("https://example.org/").unwrap()), "web");
        assert!(is_link_kind(Some("web")));
        assert!(is_link_kind(Some("github")));
        assert!(!is_link_kind(Some("nope")));
        let attrs = create_link_attrs("https://github.com/a/b/pull/42", None).unwrap();
        assert_eq!(attrs.label, "#42");
        assert_eq!(attrs.kind, "github");
        assert_eq!(attrs.custom_label, None);
        let custom = create_link_attrs("https://x.com/a", Some("  hello  ")).unwrap();
        assert_eq!(custom.label, "hello");
        assert_eq!(custom.custom_label, Some(true));
        assert!(create_link_attrs("not a url", None).is_none());
        let gh = parse_github_reference(&parse_http_url("https://github.com/o/r/issues/7").unwrap()).unwrap();
        assert_eq!(gh.r#type, "issue");
        assert_eq!(gh.number, "7");
        assert!(parse_github_reference(&parse_http_url("https://gitlab.com/o/r/issues/7").unwrap()).is_none());
    }

    #[core::prelude::v1::test]
    fn bounds_labels_and_round_trips_links() {
        let long = "a".repeat(600);
        let bounded = bound_link_label(&long);
        assert_eq!(bounded.encode_utf16().count(), MAX_LINK_LABEL_LENGTH);
        assert!(bounded.ends_with('…'));
        let emoji = format!("{}😀tail", "b".repeat(MAX_LINK_LABEL_LENGTH - 1));
        let bounded_emoji = bound_link_label(&emoji);
        assert!(bounded_emoji.encode_utf16().count() <= MAX_LINK_LABEL_LENGTH);
        let attrs = LinkAttrs { href: "https://a.com/x(1)".into(), label: "l".into(), kind: "web".into(), custom_label: None };
        assert_eq!(serialize_link(&attrs), "[l](https://a.com/x\\(1\\))");
        assert_eq!(unescape_http_link_dest("https://a.com/x\\(1\\)", false).unwrap(), "https://a.com/x(1)");
        assert!(unescape_http_link_dest("nope", false).is_none());
        let spaced = LinkAttrs { href: "https://a.com/a b".into(), ..attrs };
        assert_eq!(serialize_link(&spaced), "[l](<https://a.com/a b>)");
    }

    #[core::prelude::v1::test]
    fn cleans_github_titles() {
        assert_eq!(clean_github_page_title("Some PR · GitHub"), "Some PR");
        assert_eq!(clean_github_page_title("Fix thing by dev · Pull Request #12 · foo/bar"), "Fix thing");
        assert_eq!(clean_github_page_title("Issue title · Issue #3 · foo/bar"), "Issue title");
        assert_eq!(format_resolved_link_label("https://github.com/a/b/pull/9", Some("Hello · GitHub")), Some("#9 Hello".to_string()));
        assert_eq!(format_resolved_link_label("https://github.com/a/b/pull/9", Some("#9")), None);
        assert_eq!(format_resolved_link_label("https://example.com/", Some("  Example  ")), Some("Example".to_string()));
        assert_eq!(format_resolved_link_label("https://example.com/", Some("  ")), None);
    }
}
