//! Browser address normalization (shared/browser.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::prelude::*;
use crate::pathEncoding::*;

pub const BROWSER_STATE_URL_MAX: usize = 4_096;
pub const BROWSER_STATE_TITLE_MAX: usize = 512;
pub const BROWSER_STATE_FAVICON_MAX: usize = 128 * 1_024;

/// shared/browser.ts: asBrowserFavicon
pub fn as_browser_favicon(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let units = text.encode_utf16().count();
    if units < 1 || units > BROWSER_STATE_FAVICON_MAX {
        return None;
    }
    if text.starts_with("data:image/") {
        return Some(text.to_string());
    }
    let url = reqwest::Url::parse(text).ok()?;
    match url.scheme() {
        "http" | "https" => Some(text.to_string()),
        _ => None,
    }
}

pub fn normalize_browser_address(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("地址为空".to_string());
    }
    if trimmed.len() > 4096 {
        return Err("地址过长".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("地址包含控制字符".to_string());
    }
    let has_ws = trimmed.chars().any(|c| c.is_whitespace());
    let lower = trimmed.to_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://")) && !has_ws {
        let after_scheme = lower.find("://").map(|i| i + 3).unwrap_or(0);
        let host = trimmed[after_scheme..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        if host.is_empty() {
            return Err("地址缺少主机名".to_string());
        }
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("//") && !has_ws {
        return Ok(format!("https:{trimmed}"));
    }
    if !has_ws {
        let head = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        let head_lower = head.to_lowercase();
        let (host_part, port_part) = match head_lower.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
            _ => (head_lower.as_str(), None),
        };
        let is_localhost = host_part == "localhost"
            || host_part == "[::1]"
            || {
                let octets: Vec<&str> = host_part.split('.').collect();
                octets.len() == 4
                    && octets.first() == Some(&"127")
                    && octets
                        .iter()
                        .all(|o| !o.is_empty() && o.len() <= 3 && o.chars().all(|c| c.is_ascii_digit()))
            };
        let is_host_port = port_part.is_some()
            && !head_lower.is_empty()
            && head_lower
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'));
        if is_localhost || is_host_port {
            return Ok(format!("http://{trimmed}"));
        }
    }
    if trimmed.contains("://") && !has_ws {
        return Err("不支持的协议".to_string());
    }
    if !has_ws {
        let head = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        let (host_part, port_ok) = match head.split_once(':') {
            Some((h, p)) => (h, !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())),
            None => (head, true),
        };
        let is_domain = port_ok
            && host_part
                .split_once('.')
                .map(|(a, b)| !a.is_empty() && !b.is_empty())
                .unwrap_or(false);
        if is_domain {
            return Ok(format!("https://{trimmed}"));
        }
    }
    let engine = read_local_json("browser-prefs.json")
        .get("searchEngine")
        .and_then(Value::as_str)
        .unwrap_or("google")
        .to_string();
    let (base, param) = match engine.as_str() {
        "bing" => ("https://www.bing.com/search", "q"),
        "duckduckgo" => ("https://duckduckgo.com/", "q"),
        "baidu" => ("https://www.baidu.com/s", "wd"),
        _ => ("https://www.google.com/search", "q"),
    };
    Ok(format!(
        "{base}?{param}={}",
        url_escape_segment(trimmed)
    ))
}
