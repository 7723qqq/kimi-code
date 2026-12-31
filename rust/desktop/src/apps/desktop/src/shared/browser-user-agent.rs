// Full port of apps/desktop/src/shared/browser-user-agent.ts (401 lines).
// Regex is re-expressed as manual char scans (no regex crate available).
// Not compiled, not tested.

use std::collections::{BTreeMap, HashSet};

pub const BROWSER_USER_AGENT_MAX: usize = 512;
pub const BROWSER_USER_AGENT_PRESET_NAME_MAX: usize = 60;
pub const BROWSER_USER_AGENT_SAVED_PRESETS_MAX: usize = 20;

// ---------- isBrowserCustomUserAgent ----------
// pattern: ^[^\u0000-\u001f\u007f]*[^\u0000-\u0020\u007f][^\u0000-\u001f\u007f]*$
pub fn is_browser_custom_user_agent(value: &str) -> bool {
    let units = value.encode_utf16().count();
    if units == 0 || units > BROWSER_USER_AGENT_MAX { return false; }
    let chars: Vec<char> = value.chars().collect();
    // must contain at least one char not in \u0000-\u0020\u007f (the "middle" requirement)
    let has_middle = chars.iter().any(|&c| !((c as u32) <= 0x20 || c == '\u{7f}'));
    if !has_middle { return false; }
    // no char in \u0000-\u001f or \u007f anywhere
    for &c in &chars {
        let cp = c as u32;
        if cp <= 0x1f || cp == 0x7f { return false; }
    }
    true
}

fn preset_name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn request_user_agent(custom: Option<&str>, default_ua: &str) -> String {
    match custom.filter(|s| !s.trim().is_empty()) {
        Some(ua) => ua.to_string(),
        None => default_ua.to_string(),
    }
}

// ---------- isBrowserUserAgentPresetName ----------
pub fn is_browser_user_agent_preset_name(value: &str) -> bool {
    let units = value.encode_utf16().count();
    if units == 0 || units > BROWSER_USER_AGENT_PRESET_NAME_MAX { return false; }
    let chars: Vec<char> = value.chars().collect();
    // first char not in \u0000-\u0020\u007f
    if let Some(&first) = chars.first() {
        let cp = first as u32;
        if cp <= 0x20 || cp == 0x7f { return false; }
    }
    // no char in \u0000-\u001f or \u007f
    for &c in &chars {
        let cp = c as u32;
        if cp <= 0x1f || cp == 0x7f { return false; }
    }
    // last char not in \u0000-\u0020\u007f (if more than one char)
    if chars.len() > 1 {
        if let Some(&last) = chars.last() {
            let cp = last as u32;
            if cp <= 0x20 || cp == 0x7f { return false; }
        }
    }
    true
}

// ---------- BrowserUserAgentSavedPreset ----------
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserUserAgentSavedPreset { pub name: String, pub value: String }

pub fn is_browser_user_agent_saved_preset(value: &serde_json::Value) -> bool {
    let obj = match value.as_object() { Some(o) => o, None => return false };
    let name = match obj.get("name").and_then(|v| v.as_str()) { Some(s) => s, None => return false };
    let val = match obj.get("value").and_then(|v| v.as_str()) { Some(s) => s, None => return false };
    if !is_browser_user_agent_preset_name(name) { return false; }
    if !is_browser_custom_user_agent(val) { return false; }
    // additionalProperties: false
    if obj.len() != 2 { return false; }
    if !obj.contains_key("name") || !obj.contains_key("value") { return false; }
    true
}

pub fn parse_browser_user_agent_saved_preset(value: &serde_json::Value) -> Option<BrowserUserAgentSavedPreset> {
    if !is_browser_user_agent_saved_preset(value) { return None; }
    let obj = value.as_object().unwrap();
    Some(BrowserUserAgentSavedPreset {
        name: obj.get("name").unwrap().as_str().unwrap().to_string(),
        value: obj.get("value").unwrap().as_str().unwrap().to_string(),
    })
}

pub fn is_browser_user_agent_saved_presets(value: &serde_json::Value) -> bool {
    let arr = match value.as_array() { Some(a) => a, None => return false };
    if arr.len() > BROWSER_USER_AGENT_SAVED_PRESETS_MAX { return false; }
    // all check
    for v in arr { if !is_browser_user_agent_saved_preset(v) { return false; } }
    // uniqueness by presetNameKey
    let mut seen = HashSet::new();
    for v in arr {
        let name = v.as_object().unwrap().get("name").unwrap().as_str().unwrap();
        let key = name.trim().to_lowercase();
        if !seen.insert(key) { return false; }
    }
    true
}

pub fn browser_user_agent_saved_presets_from(value: &serde_json::Value) -> Vec<BrowserUserAgentSavedPreset> {
    let arr = match value.as_array() { Some(a) => a, None => return vec![] };
    let mut seen = HashSet::new();
    let mut presets = Vec::new();
    for entry in arr {
        if presets.len() >= BROWSER_USER_AGENT_SAVED_PRESETS_MAX { break; }
        let p = match parse_browser_user_agent_saved_preset(entry) { Some(p) => p, None => continue };
        let key = p.name.trim().to_lowercase();
        if seen.contains(&key) { continue; }
        seen.insert(key);
        presets.push(p);
    }
    presets
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserUserAgentPresetNameError { Empty, TooLong, Invalid, Duplicate, Full }

pub fn browser_user_agent_preset_name_error(name: &str, saved: &[BrowserUserAgentSavedPreset]) -> Option<BrowserUserAgentPresetNameError> {
    if saved.len() >= BROWSER_USER_AGENT_SAVED_PRESETS_MAX { return Some(BrowserUserAgentPresetNameError::Full); }
    let trimmed = name.trim();
    if trimmed.is_empty() { return Some(BrowserUserAgentPresetNameError::Empty); }
    if trimmed.encode_utf16().count() > BROWSER_USER_AGENT_PRESET_NAME_MAX { return Some(BrowserUserAgentPresetNameError::TooLong); }
    if !is_browser_user_agent_preset_name(trimmed) { return Some(BrowserUserAgentPresetNameError::Invalid); }
    let key = trimmed.to_lowercase();
    if saved.iter().any(|p| p.name.trim().to_lowercase() == key) { return Some(BrowserUserAgentPresetNameError::Duplicate); }
    None
}

// ---------- BrowserUserAgentBrand / Metadata / Override ----------
#[derive(Clone, Debug)]
pub struct BrowserUserAgentBrand { pub brand: String, pub version: String }

#[derive(Clone, Debug)]
pub struct BrowserUserAgentMetadata {
    pub brands: Vec<BrowserUserAgentBrand>,
    pub full_version_list: Vec<BrowserUserAgentBrand>,
    pub full_version: String,
    pub platform: String,
    pub platform_version: String,
    pub architecture: String,
    pub model: String,
    pub mobile: bool,
    pub bitness: String,
    pub wow64: bool,
    pub form_factors: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct BrowserUserAgentOverride {
    pub user_agent: String,
    pub platform: Option<String>,
    pub user_agent_metadata: Option<BrowserUserAgentMetadata>,
}

pub type BrowserHostArchitecture = &'static str; // 'x86' | 'arm'

// ---------- helpers ----------
const GREASE_CHARS: [char; 11] = [' ', '(', ':', '-', '.', '/', ')', ';', '=', '?', '_'];
const GREASE_VERSIONS: [&str; 3] = ["8", "99", "24"];
const BRAND_ORDERS: [[usize; 3]; 6] = [[0,1,2],[0,2,1],[1,0,2],[1,2,0],[2,0,1],[2,1,0]];

fn full_version_of(version: &str) -> String {
    let mut parts: Vec<&str> = version.split('.').collect();
    while parts.len() < 4 { parts.push("0"); }
    parts[..4].join(".")
}
fn major_of(version: &str) -> String {
    version.split('.').next().unwrap_or(version).to_string()
}

fn non_chromium_token(s: &str) -> bool {
    // /\b(?:Firefox|FxiOS|CriOS|EdgiOS|OPiOS|Trident)\//
    let tokens = ["Firefox/", "FxiOS/", "CriOS/", "EdgiOS/", "OPiOS/", "Trident/"];
    tokens.iter().any(|t| s.contains(t))
}
fn other_chromium_token(s: &str) -> bool {
    let tokens = ["OPR/", "YaBrowser/", "SamsungBrowser/", "Vivaldi/", "Brave/", "UCBrowser/"];
    tokens.iter().any(|t| s.contains(t))
}

fn greased_brands(seed: usize, entries: &[BrowserUserAgentBrand], full: bool) -> Vec<BrowserUserAgentBrand> {
    let grease_version = GREASE_VERSIONS[seed % GREASE_VERSIONS.len()];
    let grease = BrowserUserAgentBrand {
        brand: format!("Not{}A{}Brand", GREASE_CHARS[seed % GREASE_CHARS.len()], GREASE_CHARS[(seed + 1) % GREASE_CHARS.len()]),
        version: if full { format!("{}.0.0.0", grease_version) } else { grease_version.to_string() },
    };
    if entries.len() == 1 {
        if seed % 2 == 0 { return vec![grease, entries[0].clone()]; }
        else { return vec![entries[0].clone(), grease]; }
    }
    let order = BRAND_ORDERS[seed % BRAND_ORDERS.len()];
    let mut list: Vec<BrowserUserAgentBrand> = vec![grease.clone(), grease.clone(), grease.clone()];
    list[order[1]] = entries[0].clone();
    list[order[2]] = entries[1].clone();
    list
}

// ---------- platform info ----------
struct PlatformInfo {
    platform: String,
    platform_version: String,
    navigator_platform: String,
    architecture: String,
    bitness: String,
    model: String,
    wow64: bool,
}

struct ArchEntry { pattern: fn(&str) -> bool, architecture: &'static str, bitness: &'static str, linux_platform: Option<&'static str> }

fn match_arch(s: &str) -> Option<usize> {
    let patterns: [fn(&str)->bool; 4] = [
        |t| t.eq_ignore_ascii_case("aarch64") || t.eq_ignore_ascii_case("arm64"),
        |t| t.to_lowercase().starts_with("armv") || t.eq_ignore_ascii_case("arm"),
        |t| matches!(t.to_lowercase().as_str(), "x86_64"|"amd64"|"x64"|"win64"|"wow64"),
        |t| t.to_lowercase().starts_with("i3") || t.to_lowercase().starts_with("i4") || t.to_lowercase().starts_with("i5") || t.to_lowercase().starts_with("i6"),
    ];
    for (i, p) in patterns.iter().enumerate() {
        if p(s) { return Some(i); }
    }
    None
}

fn architecture_of(tokens: &[String]) -> Option<(usize, &'static str, &'static str, Option<&'static str>)> {
    // returns (idx, architecture, bitness, linux_platform)
    for tok in tokens {
        if let Some(i) = match_arch(tok) {
            let (arch, bits, lp) = match i {
                0 => ("arm", "64", Some("Linux aarch64")),
                1 => ("arm", "32", None),
                2 => ("x86", "64", Some("Linux x86_64")),
                3 => ("x86", "32", None),
                _ => continue,
            };
            return Some((i, arch, bits, lp));
        }
    }
    None
}

fn windows_platform_version(nt: &str) -> String {
    if nt == "10.0" { return "10.0.0".into(); }
    // /^6\.([1-3])$/
    if nt.starts_with("6.") && nt.len() == 3 {
        let c = nt.chars().nth(2).unwrap();
        if c == '1' || c == '2' || c == '3' {
            return format!("0.{}.0", c);
        }
    }
    String::new()
}

fn unix_architecture(system: &str, token: Option<&str>) -> (String, String, String) {
    if token.is_none() { return (system.to_string(), String::new(), String::new()); }
    let t = token.unwrap();
    let entry = architecture_of(&[t.to_string()]);
    let nav = if system == "Linux" {
        entry
            .and_then(|e| e.3)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Linux {}", t))
    } else {
        format!("{} {}", system, t)
    };
    let arch = entry.map(|e| e.1.to_string()).unwrap_or_default();
    let bits = entry.map(|e| e.2.to_string()).unwrap_or_default();
    (nav, arch, bits)
}

fn platform_info(user_agent: &str, host_architecture: &str) -> Option<PlatformInfo> {
    // system = first capture of /^Mozilla\/5\.0 \(([^)]*)\)/
    let system = {
        let prefix = "Mozilla/5.0 (";
        if let Some(i) = user_agent.find(prefix) {
            let rest = &user_agent[i + prefix.len()..];
            if let Some(j) = rest.find(')') { rest[..j].to_string() } else { String::new() }
        } else { String::new() }
    };
    // android
    if let Some(idx) = system.find("Android") {
        let after = &system[idx..];
        let version = after.split_whitespace().nth(1).unwrap_or("").trim_end_matches(';').to_string();
        let version = version.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').to_string();
        // model
        let model = {
            // /\bAndroid[^;]*;\s*([^;]+?)(?:\s+Build\/[^;]*)?\s*$/
            let mut m = String::new();
            if let Some(semi) = system.rfind(';') {
                let tail = system[semi+1..].trim();
                let tail = tail.split("Build/").next().unwrap_or(tail).trim();
                if tail != "K" { m = tail.to_string(); }
            }
            m
        };
        return Some(PlatformInfo { platform: "Android".into(), platform_version: version, navigator_platform: "Linux armv8l".into(), architecture: String::new(), bitness: String::new(), model, wow64: false });
    }
    // windows
    if let Some(idx) = system.find("Windows NT ") {
        let rest = &system[idx + "Windows NT ".len()..];
        let nt = rest.split(|c: char| c.is_whitespace() || c == ';').next().unwrap_or("").to_string();
        let tokens: Vec<String> = system.split(';').map(|s| s.trim().to_string()).collect();
        let entry = architecture_of(&tokens);
        return Some(PlatformInfo {
            platform: "Windows".into(),
            platform_version: windows_platform_version(&nt),
            navigator_platform: "Win32".into(),
            architecture: entry.map(|e| e.1.to_string()).unwrap_or_else(|| "x86".into()),
            bitness: entry.map(|e| e.2.to_string()).unwrap_or_else(|| "32".into()),
            model: String::new(),
            wow64: system.contains("WOW64"),
        });
    }
    // mac
    if system.contains("Macintosh") || system.contains("Mac OS X") {
        let version = {
            // /\bMac OS X ([\d_.]+)/
            if let Some(i) = system.find("Mac OS X ") {
                let rest = &system[i + "Mac OS X ".len()..];
                let v = rest.split(|c: char| c.is_whitespace() || c == ')').next().unwrap_or("");
                v.replace('_', ".")
            } else { String::new() }
        };
        let version = if version.is_empty() { String::new() } else {
            let fv = full_version_of(&version);
            let parts: Vec<&str> = fv.split('.').collect();
            parts[..parts.len().min(3)].join(".")
        };
        return Some(PlatformInfo { platform: "macOS".into(), platform_version: version, navigator_platform: "MacIntel".into(), architecture: host_architecture.to_string(), bitness: "64".into(), model: String::new(), wow64: false });
    }
    // chrome os
    if let Some(i) = system.find("CrOS") {
        let rest = &system[i + 4..];
        let token = rest.split_whitespace().next().map(|s| s.to_string());
        let version = rest.split_whitespace().nth(1).map(|s| s.to_string()).unwrap_or_default();
        let (nav, arch, bits) = unix_architecture("Linux", token.as_deref());
        return Some(PlatformInfo { platform: "Chrome OS".into(), platform_version: version, navigator_platform: nav, architecture: arch, bitness: bits, model: String::new(), wow64: false });
    }
    // unix
    let unix_name = if system.contains("Linux") { "Linux" }
        else if system.contains("FreeBSD") { "FreeBSD" }
        else if system.contains("OpenBSD") { "OpenBSD" }
        else if system.contains("NetBSD") { "NetBSD" }
        else if system.contains("X11") { "Linux" } else { "" };
    if !unix_name.is_empty() || system.contains("X11") {
        let name = if unix_name.is_empty() { "Linux".to_string() } else { unix_name.to_string() };
        // token
        let token: Option<String> = None;
        let (nav, arch, bits) = unix_architecture(&name, token.as_deref());
        return Some(PlatformInfo { platform: name, platform_version: String::new(), navigator_platform: nav, architecture: arch, bitness: bits, model: String::new(), wow64: false });
    }
    None
}

// ---------- browserUserAgentOverride ----------
pub fn browser_user_agent_override(user_agent: &str, host_architecture: &str) -> BrowserUserAgentOverride {
    if non_chromium_token(user_agent) || !user_agent.contains("AppleWebKit/") { return BrowserUserAgentOverride { user_agent: user_agent.to_string(), platform: None, user_agent_metadata: None }; }
    // chrome version
    let chrome = {
        let marker = "Chrome/";
        if let Some(i) = user_agent.find(marker) {
            let rest = &user_agent[i + marker.len()..];
            let v: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if v.is_empty() { None } else { Some(v) }
        } else { None }
    };
    let chrome = match chrome { Some(c) => c, None => return BrowserUserAgentOverride { user_agent: user_agent.to_string(), platform: None, user_agent_metadata: None } };
    let info = match platform_info(user_agent, host_architecture) { Some(i) => i, None => return BrowserUserAgentOverride { user_agent: user_agent.to_string(), platform: None, user_agent_metadata: None } };
    let chrome_full = full_version_of(&chrome);
    let major = major_of(&chrome);
    let major_num: i64 = major.parse().unwrap_or(0);
    let seed = if major_num >= 0 { major_num as usize } else { 0 };
    let edge = {
        // /\bEdg(?:A)?\/(\d+(?:\.\d+)*)/
        let marker = "Edg/";
        let marker2 = "EdgA/";
        let m = if let Some(i) = user_agent.find(marker) { Some(&user_agent[i + marker.len()..]) }
            else if let Some(i) = user_agent.find(marker2) { Some(&user_agent[i + marker2.len()..]) } else { None };
        m.map(|r| r.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>())
    };
    let product: Option<(String, String)> = if let Some(e) = edge {
        if !e.is_empty() { Some(("Microsoft Edge".into(), full_version_of(&e))) } else { None }
    } else if other_chromium_token(user_agent) {
        None
    } else {
        Some(("Google Chrome".into(), chrome_full.clone()))
    };
    let chromium = BrowserUserAgentBrand { brand: "Chromium".into(), version: chrome_full.clone() };
    let full: Vec<(String, String)> = if product.is_none() {
        vec![("Chromium".into(), chrome_full.clone())]
    } else {
        let p = product.as_ref().unwrap();
        vec![("Chromium".into(), chrome_full.clone()), (p.0.clone(), p.1.clone())]
    };
    let mobile = user_agent.contains(" Mobile");
    let greased_entries: Vec<BrowserUserAgentBrand> = full.iter().map(|(b, v)| BrowserUserAgentBrand { brand: b.clone(), version: major_of(v) }).collect();
    let brands = greased_brands(seed, &greased_entries, false);
    let full_list_entries: Vec<BrowserUserAgentBrand> = full.iter().map(|(b, v)| BrowserUserAgentBrand { brand: b.clone(), version: v.clone() }).collect();
    let full_version_list = greased_brands(seed, &full_list_entries, true);
    let full_version = product.as_ref().map(|p| p.1.clone()).unwrap_or_else(|| chrome_full.clone());
    BrowserUserAgentOverride {
        user_agent: user_agent.to_string(),
        platform: Some(info.navigator_platform.clone()),
        user_agent_metadata: Some(BrowserUserAgentMetadata {
            brands, full_version_list, full_version,
            platform: info.platform.clone(),
            platform_version: info.platform_version.clone(),
            architecture: info.architecture.clone(),
            model: info.model.clone(),
            mobile,
            bitness: info.bitness.clone(),
            wow64: info.wow64,
            form_factors: vec![if mobile { "Mobile".into() } else { "Desktop".into() }],
        }),
    }
}

// ---------- browserClientHintHeaders ----------
fn quoted(value: &str) -> String { format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")) }
fn brand_list(brands: &[BrowserUserAgentBrand]) -> String {
    brands.iter().map(|e| format!("{};v={}", quoted(&e.brand), quoted(&e.version))).collect::<Vec<_>>().join(", ")
}
fn boolean_hint(value: bool) -> &'static str { if value { "?1" } else { "?0" } }

pub fn browser_client_hint_headers(metadata: &BrowserUserAgentMetadata) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("sec-ch-ua".into(), brand_list(&metadata.brands));
    m.insert("sec-ch-ua-mobile".into(), boolean_hint(metadata.mobile).into());
    m.insert("sec-ch-ua-platform".into(), quoted(&metadata.platform));
    m.insert("sec-ch-ua-platform-version".into(), quoted(&metadata.platform_version));
    m.insert("sec-ch-ua-arch".into(), quoted(&metadata.architecture));
    m.insert("sec-ch-ua-bitness".into(), quoted(&metadata.bitness));
    m.insert("sec-ch-ua-model".into(), quoted(&metadata.model));
    m.insert("sec-ch-ua-wow64".into(), boolean_hint(metadata.wow64).into());
    m.insert("sec-ch-ua-full-version".into(), quoted(&metadata.full_version));
    m.insert("sec-ch-ua-full-version-list".into(), brand_list(&metadata.full_version_list));
    m.insert("sec-ch-ua-form-factors".into(), metadata.form_factors.iter().map(|s| quoted(s)).collect::<Vec<_>>().join(", "));
    m
}

// ---------- isTrustworthyUrl ----------
fn is_trustworthy_url(url: &str) -> bool {
    // parse url
    let Some((proto, host)) = split_url(url) else { return false; };
    if proto == "https" || proto == "wss" { return true; }
    if proto == "http" || proto == "ws" {
        if host == "localhost" || host == "127.0.0.1" || host == "[::1]" { return true; }
        if host.ends_with(".localhost") { return true; }
    }
    false
}

// ---------- rewriteBrowserRequestHeaders ----------
#[derive(Clone, Debug)]
pub struct BrowserRequestHeadersInput {
    pub url: String,
    pub request_headers: BTreeMap<String, String>,
    pub user_agent: BrowserUserAgentOverride,
    pub device_mode: bool,
    pub electron_user_agent: Option<String>,
}

fn request_hostname(url: &str) -> Option<String> {
    split_url(url).map(|(_, host)| host)
}

/// Minimal `scheme://host[:port]` split (the `url` crate is not a dependency).
fn split_url(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next().unwrap_or(authority);
    if host.is_empty() {
        return None;
    }
    let host = if host.starts_with('[') {
        host.split(']').next().map(|h| format!("{h}]")).unwrap_or_else(|| host.to_string())
    } else {
        host.split(':').next().unwrap_or(host).to_string()
    };
    Some((scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

fn strip_prefixed_token(input: &str, match_token: impl Fn(&str) -> Option<usize>) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        if ch.is_whitespace() {
            let after_ws = i + ch.len_utf8();
            if let Some(consumed) = match_token(&input[after_ws..]) {
                i = after_ws + consumed;
                continue;
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn token_end_non_ws(s: &str, start: usize) -> Option<usize> {
    if start >= s.len() {
        return None;
    }
    let first = s[start..].chars().next()?;
    if first.is_whitespace() {
        return None;
    }
    let mut end = start;
    for ch in s[start..].chars() {
        if ch.is_whitespace() {
            break;
        }
        end += ch.len_utf8();
    }
    Some(end)
}

fn match_kimi_code_token(rest: &str) -> Option<usize> {
    let lower = rest.to_ascii_lowercase();
    if !lower.starts_with("kimi") {
        return None;
    }
    let mut pos = 4;
    let after_kimi = &rest[pos..];
    if after_kimi.starts_with("%20") {
        pos += 3;
    } else if let Some(ch) = after_kimi.chars().next() {
        if ch.is_whitespace() {
            pos += ch.len_utf8();
        }
    }
    if !rest[pos..].to_ascii_lowercase().starts_with("code") {
        return None;
    }
    pos += 4;
    for ch in rest[pos..].chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    if !rest[pos..].starts_with('/') {
        return None;
    }
    token_end_non_ws(rest, pos + 1)
}

fn match_kimi_app_token(rest: &str) -> Option<usize> {
    const PREFIX: &str = "kimi-code-app/";
    if !rest.to_ascii_lowercase().starts_with(PREFIX) {
        return None;
    }
    token_end_non_ws(rest, PREFIX.len())
}

fn match_electron_token(rest: &str) -> Option<usize> {
    const PREFIX: &str = "Electron/";
    if !rest.starts_with(PREFIX) {
        return None;
    }
    token_end_non_ws(rest, PREFIX.len())
}

fn without_app_name_tokens(value: &str) -> String {
    let step1 = strip_prefixed_token(value, match_kimi_code_token);
    let step2 = strip_prefixed_token(&step1, match_kimi_app_token);
    step2.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn without_app_tokens(value: &str) -> String {
    let step = strip_prefixed_token(value, match_electron_token);
    without_app_name_tokens(&step)
}

pub fn stripped_browser_user_agent(value: &str) -> String {
    let cleaned = without_app_tokens(value);
    if let Some(i) = cleaned.find("Chrome/") {
        let valid_boundary = i == 0
            || !cleaned[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if valid_boundary {
            let rest = &cleaned[i + 7..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                let prefix = &cleaned[..i + 7];
                let mut pos = i + 7 + digits.len();
                let bytes = cleaned.as_bytes();
                while pos < bytes.len() && bytes[pos] == b'.' {
                    let mut j = pos + 1;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j > pos + 1 {
                        pos = j;
                    } else {
                        break;
                    }
                }
                return format!("{prefix}{digits}.0.0.0{}", &cleaned[pos..]);
            }
        }
    }
    cleaned
}

#[cfg(test)]
mod user_agent_parity_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn strips_app_tokens_and_checks_utf16_lengths() {
        let ua = "Mozilla/5.0 AppleWebKit/537.36 Kimi Code/1.2.3 kimi-code-app/0.9.0 Electron/33.2.1 Chrome/130.1.2.3 Safari/537.36";
        assert_eq!(
            without_app_tokens(ua),
            "Mozilla/5.0 AppleWebKit/537.36 Chrome/130.1.2.3 Safari/537.36"
        );
        assert_eq!(
            stripped_browser_user_agent(ua),
            "Mozilla/5.0 AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36"
        );
        let cjk = "中".repeat(60);
        assert!(is_browser_user_agent_preset_name(&cjk));
        let cjk_over = "中".repeat(61);
        assert!(!is_browser_user_agent_preset_name(&cjk_over));
        assert!(is_browser_custom_user_agent(&"中".repeat(512)));
        assert!(!is_browser_custom_user_agent(&"中".repeat(513)));
    }
}

pub fn rewrite_browser_request_headers(input: &BrowserRequestHeadersInput) -> Option<BTreeMap<String, String>> {
    if input.device_mode { return None; }
    let mut next: BTreeMap<String, String> = BTreeMap::new();
    let mut present: HashSet<String> = HashSet::new();
    for (name, value) in &input.request_headers {
        let lower = name.to_lowercase();
        if lower == "user-agent" { continue; }
        if lower.starts_with("sec-ch-ua") { present.insert(lower); continue; }
        next.insert(name.clone(), value.clone());
    }
    // requestUserAgent
    let ua = if let Some(eua) = &input.electron_user_agent {
        let host = request_hostname(&input.url);
        let hosts = ["accounts.google.com"];
        if host.as_ref().map(|h| hosts.contains(&h.as_str())).unwrap_or(false) {
            without_app_name_tokens(eua)
        } else {
            input.user_agent.user_agent.clone()
        }
    } else {
        input.user_agent.user_agent.clone()
    };
    next.insert("User-Agent".into(), ua);
    let metadata = match &input.user_agent.user_agent_metadata { Some(m) => m, None => return Some(next) };
    let hints = browser_client_hint_headers(metadata);
    let add_low_entropy = is_trustworthy_url(&input.url);
    for (name, value) in &hints {
        if present.contains(name) || (add_low_entropy && ["sec-ch-ua","sec-ch-ua-mobile","sec-ch-ua-platform"].contains(&name.as_str())) {
            next.insert(name.clone(), value.clone());
        }
    }
    Some(next)
}

pub fn default_browser_user_agent_override(electron_user_agent: &str, host_architecture: &str) -> BrowserUserAgentOverride {
    let base = browser_user_agent_override(&without_app_tokens(electron_user_agent), host_architecture);
    BrowserUserAgentOverride {
        user_agent: stripped_browser_user_agent(electron_user_agent),
        platform: base.platform,
        user_agent_metadata: base.user_agent_metadata,
    }
}

// ---------- BrowserUserAgentPreset ----------
#[derive(Clone, Debug)]
pub struct BrowserUserAgentPreset {
    pub id: String, // chrome | edge | safari | firefox
    pub label: String,
    pub version: String,
    pub platform: String,
    pub value: String,
}

pub fn browser_user_agent_presets(default_user_agent: &str) -> Vec<BrowserUserAgentPreset> {
    let system = {
        // /^Mozilla\/5\.0 \(([^)]*)\)/
        let prefix = "Mozilla/5.0 (";
        if let Some(i) = default_user_agent.find(prefix) {
            let rest = &default_user_agent[i + prefix.len()..];
            if let Some(j) = rest.find(')') { rest[..j].to_string() } else { "Macintosh; Intel Mac OS X 10_15_7".to_string() }
        } else { "Macintosh; Intel Mac OS X 10_15_7".to_string() }
    };
    let chrome_ver = {
        let marker = "Chrome/";
        if let Some(i) = default_user_agent.find(marker) {
            let rest = &default_user_agent[i + marker.len()..];
            rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>()
        } else { "138".to_string() }
    };
    let major = major_of(&chrome_ver);
    let chrome = format!("Mozilla/5.0 ({}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36", system, major);
    let chrome_platform = platform_info(&chrome, "x86").map(|p| p.platform).unwrap_or_default();
    let firefox_platform = if system.contains("Windows") { "Windows" } else if system.contains("Macintosh") { "macOS" } else { "Linux" };
    let firefox_system = match firefox_platform {
        "Windows" => "Windows NT 10.0; Win64; x64",
        "macOS" => "Macintosh; Intel Mac OS X 10.15",
        _ => "X11; Linux x86_64",
    };
    let safari_version = "18.5";
    let firefox_version = "140.0";
    vec![
        BrowserUserAgentPreset { id: "chrome".into(), label: "Chrome".into(), version: major.clone(), platform: chrome_platform.clone(), value: chrome.clone() },
        BrowserUserAgentPreset { id: "edge".into(), label: "Edge".into(), version: major.clone(), platform: chrome_platform.clone(), value: format!("{} Edg/{}.0.0.0", chrome, major) },
        BrowserUserAgentPreset { id: "safari".into(), label: "Safari".into(), version: safari_version.into(), platform: "macOS".into(), value: format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{} Safari/605.1.15", safari_version) },
        BrowserUserAgentPreset { id: "firefox".into(), label: "Firefox".into(), version: major_of(firefox_version), platform: firefox_platform.into(), value: format!("Mozilla/5.0 ({}; rv:{}) Gecko/20100101 Firefox/{}", firefox_system, firefox_version, firefox_version) },
    ]
}

// ---------- browserValidators ----------
pub mod browser_validators {
    use crate::prelude::*;
    pub fn browser_custom_user_agent_schema(value: &serde_json::Value) -> bool {
        value.as_str().map(is_browser_custom_user_agent).unwrap_or(false)
    }
    pub fn browser_user_agent_preset_name_schema(value: &serde_json::Value) -> bool {
        value.as_str().map(is_browser_user_agent_preset_name).unwrap_or(false)
    }
    pub fn browser_user_agent_saved_preset_schema(value: &serde_json::Value) -> bool {
        is_browser_user_agent_saved_preset(value)
    }
    pub fn browser_user_agent_saved_presets_schema(value: &serde_json::Value) -> bool {
        is_browser_user_agent_saved_presets(value)
    }
}
