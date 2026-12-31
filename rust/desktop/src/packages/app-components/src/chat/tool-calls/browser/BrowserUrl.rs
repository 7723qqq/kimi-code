//! Port of `packages/app-components/src/chat/tool-calls/browser/BrowserUrl.vue` (133 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/tool-calls/browser/BrowserUrl.vue";
pub const TS_LINES: usize = 133;

pub const TS_FUNCTIONS: &[&str] = &["parseParts", "displayParamValue"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const LONG_PARAM_CHARS: usize = 32;
pub const PARAM_HEAD_CHARS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlParamPart {
    pub key: String,
    pub value: Option<String>,
    pub long: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserUrlParts {
    pub scheme: String,
    pub host: String,
    pub path: String,
    pub params: Vec<UrlParamPart>,
    pub hash: String,
}

pub fn decode(raw: &str) -> Option<BrowserUrlParts> {
    parse_parts(raw)
}

pub fn toggle(expanded: &mut bool) -> bool {
    *expanded = !*expanded;
    *expanded
}

pub fn parse_parts(raw: &str) -> Option<BrowserUrlParts> {
    let parsed = url::Url::parse(raw).ok()?;
    let scheme_name = parsed.scheme();
    if scheme_name != "http" && scheme_name != "https" {
        return None;
    }
    let host_only = parsed.host_str()?;
    let authority = match parsed.port() {
        Some(port) => format!("{host_only}:{port}"),
        None => host_only.to_string(),
    };
    let host = if !parsed.username().is_empty() || parsed.password().is_some() {
        match parsed.password() {
            Some(pw) => format!("{}:{pw}@{authority}", parsed.username()),
            None => format!("{}@{authority}", parsed.username()),
        }
    } else {
        authority
    };
    let params = match parsed.query() {
        None | Some("") => Vec::new(),
        Some(q) => q
            .split('&')
            .map(|pair| {
                let (key, value) = match pair.split_once('=') {
                    Some((k, v)) => (k.to_string(), Some(v.to_string())),
                    None => (pair.to_string(), None),
                };
                let long = value.as_deref().is_some_and(|v| v.chars().count() > LONG_PARAM_CHARS);
                UrlParamPart { key, value, long }
            })
            .collect(),
    };
    let hash = parsed.fragment().map(|f| format!("#{f}")).unwrap_or_default();
    Some(BrowserUrlParts {
        scheme: format!("{scheme_name}://"),
        host,
        path: parsed.path().to_string(),
        params,
        hash,
    })
}

pub fn display_param_value(value: &str, expanded: bool) -> String {
    if !expanded && value.chars().count() > LONG_PARAM_CHARS {
        let head: String = value.chars().take(PARAM_HEAD_CHARS).collect();
        format!("{head}…")
    } else {
        value.to_string()
    }
}

pub fn browser_url_el(raw: &str, expanded: bool, th: Theme) -> Div {
    let Some(parts) = parse_parts(raw) else {
        return div().text_size(px(11.)).text_color(th.muted).child(raw.to_string());
    };
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .text_size(px(11.))
        .child(div().text_color(th.faint).child(parts.scheme))
        .child(div().font_weight(FontWeight::MEDIUM).text_color(th.text).child(parts.host))
        .child(div().text_color(th.muted).child(parts.path));
    for (idx, p) in parts.params.iter().enumerate() {
        let sep = if idx == 0 { "?" } else { "&" };
        let val = p
            .value
            .as_deref()
            .map(|v| format!("={}", display_param_value(v, expanded)))
            .unwrap_or_default();
        row = row.child(div().text_color(th.accent).child(format!("{sep}{}{val}", p.key)));
    }
    if !parts.hash.is_empty() {
        row = row.child(div().text_color(th.faint).child(parts.hash));
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn splits_http_urls_and_truncates_long_query_values() {
        assert!(parse_parts("ftp://example.com/a").is_none());
        let long_val = "x".repeat(40);
        let url = format!("https://example.com:8443/search?q={long_val}&flag#top");
        let parts = parse_parts(&url).unwrap();
        assert_eq!(parts.scheme, "https://");
        assert_eq!(parts.host, "example.com:8443");
        assert_eq!(parts.path, "/search");
        assert_eq!(parts.params.len(), 2);
        assert!(parts.params[0].long);
        assert_eq!(parts.params[1].value, None);
        assert_eq!(parts.hash, "#top");
        assert!(display_param_value(&long_val, false).ends_with('…'));
        assert_eq!(display_param_value(&long_val, true), long_val);
    }
}
