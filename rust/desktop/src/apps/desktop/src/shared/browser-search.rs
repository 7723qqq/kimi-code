//! Port of apps/desktop/src/shared/browser-search.ts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrowserSearchEngineDef {
    pub key: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub parameter: &'static str,
}

pub const BROWSER_SEARCH_ENGINES: &[BrowserSearchEngineDef] = &[
    BrowserSearchEngineDef {
        key: "google",
        name: "Google",
        url: "https://www.google.com/search",
        parameter: "q",
    },
    BrowserSearchEngineDef {
        key: "bing",
        name: "Bing",
        url: "https://www.bing.com/search",
        parameter: "q",
    },
    BrowserSearchEngineDef {
        key: "duckduckgo",
        name: "DuckDuckGo",
        url: "https://duckduckgo.com/",
        parameter: "q",
    },
    BrowserSearchEngineDef {
        key: "baidu",
        name: "Baidu",
        url: "https://www.baidu.com/s",
        parameter: "wd",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSearchEngine {
    Google,
    Bing,
    DuckDuckGo,
    Baidu,
}

impl BrowserSearchEngine {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "google" => Some(Self::Google),
            "bing" => Some(Self::Bing),
            "duckduckgo" => Some(Self::DuckDuckGo),
            "baidu" => Some(Self::Baidu),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Bing => "bing",
            Self::DuckDuckGo => "duckduckgo",
            Self::Baidu => "baidu",
        }
    }

    pub fn def(self) -> &'static BrowserSearchEngineDef {
        BROWSER_SEARCH_ENGINES
            .iter()
            .find(|engine| engine.key == self.key())
            .expect("search engine definition")
    }
}

pub fn is_browser_search_engine(value: &str) -> bool {
    BrowserSearchEngine::parse(value).is_some()
}

fn encode_form_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if byte.is_ascii_alphanumeric() || matches!(ch, '*' | '-' | '.' | '_') {
            out.push(ch);
        } else if *byte == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

pub fn browser_search_url(query: &str, engine: BrowserSearchEngine) -> String {
    let def = engine.def();
    format!("{}?{}={}", def.url, def.parameter, encode_form_component(query))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAddressKind {
    Http,
    Url,
    Domain,
    Search,
}

fn has_delimiter_or_end(input: &str, index: usize) -> bool {
    match input[index..].chars().next() {
        None => true,
        Some(ch) => matches!(ch, '/' | '?' | '#'),
    }
}

fn is_local_host(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut idx = if lower.starts_with("localhost") {
        "localhost".len()
    } else if lower.starts_with("[::1]") {
        "[::1]".len()
    } else if lower.starts_with("127.") {
        let mut i = 4usize;
        for part in 0..3 {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let digits = i - start;
            if digits == 0 || digits > 3 {
                return false;
            }
            if part < 2 {
                if bytes.get(i) != Some(&b'.') {
                    return false;
                }
                i += 1;
            }
        }
        i
    } else {
        return false;
    };
    if lower[idx..].starts_with(':') {
        let digits = lower[idx + 1..]
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits == 0 {
            return false;
        }
        idx += 1 + digits;
    }
    has_delimiter_or_end(input, idx)
}

fn is_host_port(input: &str) -> bool {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-') {
            i += 1;
        } else {
            break;
        }
    }
    if i == 0 || bytes.get(i) != Some(&b':') {
        return false;
    }
    i += 1;
    let digits = bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    i += digits;
    has_delimiter_or_end(input, i)
}

fn is_explicit_url(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    if lower.starts_with("http:") || lower.starts_with("https:") {
        return true;
    }
    let bytes = input.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1usize;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'+' | b'.' | b'-'))
    {
        i += 1;
    }
    input[i..].starts_with("://")
}

fn is_domain(input: &str) -> bool {
    if input.is_empty() {
        return false;
    }
    let mut dot: Option<usize> = None;
    for (index, ch) in input.char_indices() {
        if ch == '.' {
            dot = Some(index);
            break;
        }
        if ch.is_whitespace() || matches!(ch, '/' | ':') {
            return false;
        }
    }
    let Some(dot) = dot else {
        return false;
    };
    if dot == 0 {
        return false;
    }
    let mut end = dot + 1;
    let mut second_chars = 0usize;
    while end < input.len() {
        let ch = input[end..].chars().next().unwrap_or('\0');
        if ch.is_whitespace() || matches!(ch, '/' | ':') {
            break;
        }
        second_chars += 1;
        end += ch.len_utf8();
    }
    if second_chars == 0 {
        return false;
    }
    if input[end..].starts_with(':') {
        let digits = input[end + 1..]
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits == 0 {
            return false;
        }
        end += 1 + digits;
    }
    has_delimiter_or_end(input, end)
}

pub fn browser_address_kind(input: &str) -> BrowserAddressKind {
    if is_local_host(input) || is_host_port(input) {
        return BrowserAddressKind::Http;
    }
    if is_explicit_url(input) {
        return BrowserAddressKind::Url;
    }
    if is_domain(input) {
        return BrowserAddressKind::Domain;
    }
    BrowserAddressKind::Search
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_search_urls_with_form_encoding() {
        assert!(is_browser_search_engine("baidu"));
        assert!(!is_browser_search_engine("yahoo"));
        assert_eq!(
            browser_search_url("hello world&x=1", BrowserSearchEngine::Google),
            "https://www.google.com/search?q=hello+world%26x%3D1"
        );
        assert_eq!(
            browser_search_url("测试", BrowserSearchEngine::Baidu),
            "https://www.baidu.com/s?wd=%E6%B5%8B%E8%AF%95"
        );
        assert_eq!(
            browser_search_url("rust", BrowserSearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=rust"
        );
    }

    #[core::prelude::v1::test]
    fn classifies_addresses() {
        assert_eq!(browser_address_kind("localhost:3000/app"), BrowserAddressKind::Http);
        assert_eq!(browser_address_kind("127.0.0.1"), BrowserAddressKind::Http);
        assert_eq!(browser_address_kind("[::1]:8080"), BrowserAddressKind::Http);
        assert_eq!(browser_address_kind("example.com:8080/x"), BrowserAddressKind::Http);
        assert_eq!(browser_address_kind("https://example.com"), BrowserAddressKind::Url);
        assert_eq!(browser_address_kind("ftp://example.com/a"), BrowserAddressKind::Url);
        assert_eq!(browser_address_kind("example.com/path"), BrowserAddressKind::Domain);
        assert_eq!(browser_address_kind("rust lang"), BrowserAddressKind::Search);
        assert_eq!(browser_address_kind("justtext"), BrowserAddressKind::Search);
        assert_eq!(browser_address_kind("example."), BrowserAddressKind::Search);
    }
}