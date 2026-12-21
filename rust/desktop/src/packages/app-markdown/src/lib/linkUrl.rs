//! Port of packages/app-markdown/src/lib/linkUrl.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

const COMMON_SECOND_LEVEL_SUFFIXES: [&str; 11] = [
    "ac", "co", "com", "edu", "go", "gov", "mil", "ne", "net", "or", "org",
];

pub fn registered_domain(hostname: &str) -> String {
    if hostname.is_empty() {
        return String::new();
    }
    if hostname.starts_with('[') || hostname.contains(':') {
        return hostname.to_string();
    }
    if is_ipv4(hostname) {
        return hostname.to_string();
    }
    let labels: Vec<&str> = hostname.split('.').filter(|label| !label.is_empty()).collect();
    if labels.len() <= 2 {
        return hostname.to_string();
    }
    let tld = labels[labels.len() - 1].to_ascii_lowercase();
    let sld = labels[labels.len() - 2].to_ascii_lowercase();
    if tld.len() == 2 && COMMON_SECOND_LEVEL_SUFFIXES.contains(&sld.as_str()) {
        return labels[labels.len() - 3..].join(".");
    }
    labels[labels.len() - 2..].join(".")
}

fn is_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 3 && part.chars().all(|c| c.is_ascii_digit()) && part.parse::<u16>().is_ok_and(|n| n <= 255)
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkUrlParts {
    pub leading: String,
    pub domain: String,
    pub trailing: String,
}

struct ParsedHttpUrl {
    protocol: String,
    username: String,
    password: String,
    hostname: String,
    port: String,
    pathname: String,
    search: String,
    hash: String,
}

fn parse_http_url(href: &str) -> Option<ParsedHttpUrl> {
    let lower = href.to_ascii_lowercase();
    let protocol = if lower.starts_with("http://") {
        "http:"
    } else if lower.starts_with("https://") {
        "https:"
    } else {
        return None;
    };
    let rest = &href[protocol.len() + 2..];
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
    let (hostname, port) = if hostport.starts_with('[') {
        let end = hostport.find(']')?;
        let host = hostport[..=end].to_string();
        let port = hostport[end + 1..].strip_prefix(':').unwrap_or("").to_string();
        (host, port)
    } else {
        match hostport.rfind(':') {
            Some(idx) if !hostport[idx + 1..].contains(':') => {
                (hostport[..idx].to_string(), hostport[idx + 1..].to_string())
            }
            _ => (hostport.to_string(), String::new()),
        }
    };
    if hostname.is_empty() {
        return None;
    }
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

pub fn link_url_parts(href: &str) -> Option<LinkUrlParts> {
    let url = parse_http_url(href)?;
    let host = url.hostname;
    let bare_host = host.strip_suffix('.').unwrap_or(&host).to_string();
    let mut domain = registered_domain(&bare_host);
    if bare_host != domain && !bare_host.ends_with(&format!(".{}", domain)) {
        domain = bare_host.clone();
    }
    let subdomain = if bare_host.len() > domain.len() {
        bare_host[..bare_host.len() - domain.len()].to_string()
    } else {
        String::new()
    };
    let userinfo = if url.username.is_empty() && url.password.is_empty() {
        String::new()
    } else if url.password.is_empty() {
        format!("{}@", url.username)
    } else {
        format!("{}:{}@", url.username, url.password)
    };
    let trailing_dot = if host.len() > bare_host.len() { "." } else { "" };
    let port = if url.port.is_empty() { String::new() } else { format!(":{}", url.port) };
    Some(LinkUrlParts {
        leading: format!("{}//{}{}", url.protocol, userinfo, subdomain),
        domain,
        trailing: format!("{}{}{}{}{}", trailing_dot, port, url.pathname, url.search, url.hash),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn extracts_registered_domains() {
        assert_eq!(registered_domain("docs.example.co.uk"), "example.co.uk");
        assert_eq!(registered_domain("api.github.com"), "github.com");
        assert_eq!(registered_domain("127.0.0.1"), "127.0.0.1");
        assert_eq!(registered_domain("[::1]"), "[::1]");
    }

    #[core::prelude::v1::test]
    fn splits_http_links_around_domain() {
        assert_eq!(
            link_url_parts("https://user:pw@docs.example.co.uk:8443/a?b=1#c").unwrap(),
            LinkUrlParts {
                leading: "https://user:pw@docs.".to_string(),
                domain: "example.co.uk".to_string(),
                trailing: ":8443/a?b=1#c".to_string(),
            }
        );
        assert_eq!(
            link_url_parts("http://example.com").unwrap(),
            LinkUrlParts { leading: "http://".to_string(), domain: "example.com".to_string(), trailing: "/".to_string() }
        );
        assert!(link_url_parts("mailto:a@b.com").is_none());
    }
}