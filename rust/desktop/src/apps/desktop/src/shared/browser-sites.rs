//! Port of apps/desktop/src/shared/browser-sites.ts.

use super::browser_autoplay::BrowserSiteAutoplay;
use super::browser_sound::BrowserSiteSound;
use reqwest::Url;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

pub const BROWSER_SITE_PERMISSIONS: [&str; 9] = [
    "location",
    "camera",
    "microphone",
    "notifications",
    "clipboard",
    "clipboardWrite",
    "fullscreen",
    "midi",
    "midiSysex",
];

const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn is_browser_site_permission(value: &Value) -> bool {
    value
        .as_str()
        .map(|text| BROWSER_SITE_PERMISSIONS.contains(&text))
        .unwrap_or(false)
}

pub fn is_browser_site_setting(value: &Value) -> bool {
    matches!(value.as_str(), Some("ask" | "allow" | "block"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BrowserSitePermission {
    Location,
    Camera,
    Microphone,
    Notifications,
    Clipboard,
    ClipboardWrite,
    Fullscreen,
    Midi,
    MidiSysex,
}

impl BrowserSitePermission {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "location" => Some(Self::Location),
            "camera" => Some(Self::Camera),
            "microphone" => Some(Self::Microphone),
            "notifications" => Some(Self::Notifications),
            "clipboard" => Some(Self::Clipboard),
            "clipboardWrite" => Some(Self::ClipboardWrite),
            "fullscreen" => Some(Self::Fullscreen),
            "midi" => Some(Self::Midi),
            "midiSysex" => Some(Self::MidiSysex),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Location => "location",
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Notifications => "notifications",
            Self::Clipboard => "clipboard",
            Self::ClipboardWrite => "clipboardWrite",
            Self::Fullscreen => "fullscreen",
            Self::Midi => "midi",
            Self::MidiSysex => "midiSysex",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSiteSetting {
    Ask,
    Allow,
    Block,
}

impl BrowserSiteSetting {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ask" => Some(Self::Ask),
            "allow" => Some(Self::Allow),
            "block" => Some(Self::Block),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Allow => "allow",
            Self::Block => "block",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSiteRecord {
    pub origin: String,
    pub last_visited_at: f64,
    pub permissions: BTreeMap<BrowserSitePermission, BrowserSiteSetting>,
    pub autoplay: Option<BrowserSiteAutoplay>,
    pub sound: Option<BrowserSiteSound>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSiteInfo {
    pub site: BrowserSiteRecord,
    pub cookie_count: u64,
}

impl BrowserSiteRecord {
    pub fn to_value(&self) -> Value {
        let mut out = serde_json::Map::new();
        out.insert("origin".into(), json!(self.origin));
        out.insert("lastVisitedAt".into(), json!(self.last_visited_at));
        let mut permissions = serde_json::Map::new();
        for (permission, setting) in &self.permissions {
            permissions.insert(permission.as_str().to_string(), json!(setting.as_str()));
        }
        out.insert("permissions".into(), Value::Object(permissions));
        if let Some(autoplay) = self.autoplay {
            out.insert("autoplay".into(), json!(autoplay.as_str()));
        }
        if let Some(sound) = self.sound {
            out.insert("sound".into(), json!(sound.as_str()));
        }
        Value::Object(out)
    }
}

impl BrowserSiteInfo {
    pub fn to_value(&self) -> Value {
        let mut out = match self.site.to_value() {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        out.insert("cookieCount".into(), json!(self.cookie_count));
        Value::Object(out)
    }
}

impl BrowserSitePermissionUpdate {
    pub fn to_value(&self) -> Value {
        json!({
            "origin": self.origin,
            "permission": self.permission.as_str(),
            "setting": self.setting.as_str(),
        })
    }
}

impl BrowserSiteAutoplayUpdate {
    pub fn to_value(&self) -> Value {
        json!({ "origin": self.origin, "setting": self.setting.as_str() })
    }
}

impl BrowserSiteSoundUpdate {
    pub fn to_value(&self) -> Value {
        json!({ "origin": self.origin, "setting": self.setting.as_str() })
    }
}

fn parse_site_autoplay(value: &Value) -> Option<BrowserSiteAutoplay> {
    match value.as_str()? {
        "default" => Some(BrowserSiteAutoplay::Default),
        "allow" => Some(BrowserSiteAutoplay::Allow),
        "block" => Some(BrowserSiteAutoplay::Block),
        _ => None,
    }
}

fn parse_site_sound(value: &Value) -> Option<BrowserSiteSound> {
    match value.as_str()? {
        "default" => Some(BrowserSiteSound::Default),
        "on" => Some(BrowserSiteSound::On),
        "muted" => Some(BrowserSiteSound::Muted),
        _ => None,
    }
}

fn js_trim_url(input: &str) -> &str {
    input.trim_matches(|ch: char| ch <= ' ')
}

pub fn browser_site_origin(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if utf16_len(text) > 32768 {
        return None;
    }
    let url = Url::parse(js_trim_url(text)).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

fn parse_permissions(value: &Value) -> Option<BTreeMap<BrowserSitePermission, BrowserSiteSetting>> {
    let map = value.as_object()?;
    let mut permissions = BTreeMap::new();
    for (key, setting) in map {
        let permission = BrowserSitePermission::parse(key)?;
        let parsed = BrowserSiteSetting::parse(setting.as_str()?)?;
        permissions.insert(permission, parsed);
    }
    Some(permissions)
}

pub fn as_browser_site_record(value: &Value) -> Option<BrowserSiteRecord> {
    let obj = value.as_object()?;
    let raw_origin = obj.get("origin")?;
    if !raw_origin.is_string() || utf16_len(raw_origin.as_str()?) > 32768 {
        return None;
    }
    let origin = browser_site_origin(raw_origin)?;
    let last_visited_at = obj.get("lastVisitedAt")?.as_f64()?;
    let permissions = parse_permissions(obj.get("permissions")?)?;
    let autoplay = match obj.get("autoplay") {
        None => None,
        Some(value) => Some(parse_site_autoplay(value)?),
    };
    let sound = match obj.get("sound") {
        None => None,
        Some(value) => Some(parse_site_sound(value)?),
    };
    Some(BrowserSiteRecord { origin, last_visited_at, permissions, autoplay, sound })
}

pub fn as_browser_site_info(value: &Value) -> Option<BrowserSiteInfo> {
    let obj = value.as_object()?;
    let cookie_count = obj.get("cookieCount")?;
    let cookie_count = if let Some(number) = cookie_count.as_u64() {
        if number > MAX_SAFE_INTEGER {
            return None;
        }
        number
    } else {
        let number = cookie_count.as_f64()?;
        if !number.is_finite()
            || number.fract() != 0.0
            || number < 0.0
            || number > MAX_SAFE_INTEGER as f64
        {
            return None;
        }
        number as u64
    };
    let site = as_browser_site_record(value)?;
    Some(BrowserSiteInfo { site, cookie_count })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSitePermissionUpdate {
    pub origin: String,
    pub permission: BrowserSitePermission,
    pub setting: BrowserSiteSetting,
}

pub fn as_browser_site_permission_update(value: &Value) -> Option<BrowserSitePermissionUpdate> {
    let obj = value.as_object()?;
    let raw_origin = obj.get("origin")?;
    if !raw_origin.is_string() || utf16_len(raw_origin.as_str()?) > 32768 {
        return None;
    }
    let origin = browser_site_origin(raw_origin)?;
    let permission = BrowserSitePermission::parse(obj.get("permission")?.as_str()?)?;
    let setting = BrowserSiteSetting::parse(obj.get("setting")?.as_str()?)?;
    Some(BrowserSitePermissionUpdate { origin, permission, setting })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSiteAutoplayUpdate {
    pub origin: String,
    pub setting: BrowserSiteAutoplay,
}

pub fn as_browser_site_autoplay_update(value: &Value) -> Option<BrowserSiteAutoplayUpdate> {
    let obj = value.as_object()?;
    if obj.len() != 2 {
        return None;
    }
    let raw_origin = obj.get("origin")?;
    let origin = browser_site_origin(raw_origin)?;
    let setting = parse_site_autoplay(obj.get("setting")?)?;
    Some(BrowserSiteAutoplayUpdate { origin, setting })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserSiteSoundUpdate {
    pub origin: String,
    pub setting: BrowserSiteSound,
}

pub fn as_browser_site_sound_update(value: &Value) -> Option<BrowserSiteSoundUpdate> {
    let obj = value.as_object()?;
    if obj.len() != 2 {
        return None;
    }
    let raw_origin = obj.get("origin")?;
    let origin = browser_site_origin(raw_origin)?;
    let setting = parse_site_sound(obj.get("setting")?)?;
    Some(BrowserSiteSoundUpdate { origin, setting })
}

fn is_browser_id(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let units = utf16_len(text);
    (1..=128).contains(&units)
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserPermissionRequest {
    pub request_id: String,
    pub browser_id: String,
    pub origin: String,
    pub permissions: Vec<BrowserSitePermission>,
}

pub fn as_browser_permission_request(value: &Value) -> Option<BrowserPermissionRequest> {
    let obj = value.as_object()?;
    let request_id = obj.get("requestId")?;
    if !is_browser_id(request_id) {
        return None;
    }
    let browser_id = obj.get("browserId")?;
    if !is_browser_id(browser_id) {
        return None;
    }
    let origin_value = obj.get("origin")?;
    let raw_origin = origin_value.as_str()?;
    if utf16_len(raw_origin) > 32768 {
        return None;
    }
    let origin = browser_site_origin(origin_value)?;
    let items = obj.get("permissions")?.as_array()?;
    if items.is_empty() || items.len() > BROWSER_SITE_PERMISSIONS.len() {
        return None;
    }
    let mut permissions = Vec::with_capacity(items.len());
    for item in items {
        permissions.push(BrowserSitePermission::parse(item.as_str()?)?);
    }
    Some(BrowserPermissionRequest {
        request_id: request_id.as_str()?.to_string(),
        browser_id: browser_id.as_str()?.to_string(),
        origin,
        permissions,
    })
}

pub fn as_browser_permission_requests(value: &Value) -> Option<Vec<BrowserPermissionRequest>> {
    let items = value.as_array()?;
    if items.len() > 64 {
        return None;
    }
    items.iter().map(as_browser_permission_request).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserPermissionDecision {
    AllowOnce,
    AllowAlways,
    Block,
}

impl BrowserPermissionDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AllowOnce => "allow-once",
            Self::AllowAlways => "allow-always",
            Self::Block => "block",
        }
    }
}

pub fn as_browser_permission_decision(value: &Value) -> Option<(String, BrowserPermissionDecision)> {
    let obj = value.as_object()?;
    if obj.len() != 2 {
        return None;
    }
    let request_id = obj.get("requestId")?;
    if !is_browser_id(request_id) {
        return None;
    }
    let decision = match obj.get("decision")?.as_str()? {
        "allow-once" => BrowserPermissionDecision::AllowOnce,
        "allow-always" => BrowserPermissionDecision::AllowAlways,
        "block" => BrowserPermissionDecision::Block,
        _ => return None,
    };
    Some((request_id.as_str()?.to_string(), decision))
}

pub fn as_browser_system_permission_states(
    value: &Value,
) -> Option<Vec<BrowserSitePermission>> {
    let items = value.as_array()?;
    if items.len() > BROWSER_SITE_PERMISSIONS.len() {
        return None;
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for item in items {
        let permission = BrowserSitePermission::parse(item.as_str()?)?;
        if seen.insert(permission) {
            result.push(permission);
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_autoplay::BrowserSiteAutoplay;
    use crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[core::prelude::v1::test]
    fn normalizes_http_origins() {
        assert_eq!(
            browser_site_origin(&json!("https://Example.COM:443/a?b=1")).as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            browser_site_origin(&json!(" http://example.com:8080/ ")).as_deref(),
            Some("http://example.com:8080")
        );
        assert_eq!(browser_site_origin(&json!("file:///tmp/x")), None);
        assert_eq!(browser_site_origin(&json!("not a url")), None);
        assert_eq!(browser_site_origin(&json!(3)), None);
    }

    #[core::prelude::v1::test]
    fn parses_site_records_and_info() {
        let value = json!({
            "origin": "https://Example.com/path",
            "lastVisitedAt": 42,
            "permissions": {"camera": "allow", "midi": "block"},
            "autoplay": "allow",
            "sound": "muted",
            "cookieCount": 7,
            "ignored": true
        });
        let info = as_browser_site_info(&value).unwrap();
        assert_eq!(info.site.origin, "https://example.com");
        assert_eq!(info.site.last_visited_at, 42.0);
        assert_eq!(info.cookie_count, 7);
        let mut permissions = BTreeMap::new();
        permissions.insert(BrowserSitePermission::Camera, BrowserSiteSetting::Allow);
        permissions.insert(BrowserSitePermission::Midi, BrowserSiteSetting::Block);
        assert_eq!(info.site.permissions, permissions);
        assert_eq!(info.site.autoplay, Some(BrowserSiteAutoplay::Allow));
        assert_eq!(info.site.sound, Some(BrowserSiteSound::Muted));
        assert!(as_browser_site_record(&json!({
            "origin": "https://example.com", "lastVisitedAt": 1, "permissions": {"unknown": "allow"}
        }))
        .is_none());
        assert!(as_browser_site_info(&json!({
            "origin": "https://example.com", "lastVisitedAt": 1, "permissions": {}, "cookieCount": 1.5
        }))
        .is_none());
        assert!(as_browser_site_record(&json!({
            "origin": "https://example.com", "lastVisitedAt": 1, "permissions": {}, "autoplay": "muted"
        }))
        .is_none());
    }

    #[core::prelude::v1::test]
    fn parses_site_updates() {
        let permission = as_browser_site_permission_update(&json!({
            "origin": "https://A.com/x", "permission": "camera", "setting": "allow", "extra": 1
        }))
        .unwrap();
        assert_eq!(permission.origin, "https://a.com");
        assert_eq!(permission.permission, BrowserSitePermission::Camera);
        assert_eq!(permission.setting, BrowserSiteSetting::Allow);
        assert!(as_browser_site_permission_update(&json!({
            "origin": "ftp://a.com", "permission": "camera", "setting": "allow"
        }))
        .is_none());
        let autoplay = as_browser_site_autoplay_update(&json!({
            "origin": "https://a.com", "setting": "block"
        }))
        .unwrap();
        assert_eq!(autoplay.setting, BrowserSiteAutoplay::Block);
        assert!(as_browser_site_autoplay_update(&json!({
            "origin": "https://a.com", "setting": "block", "extra": 1
        }))
        .is_none());
        let sound = as_browser_site_sound_update(&json!({
            "origin": "https://a.com", "setting": "on"
        }))
        .unwrap();
        assert_eq!(sound.setting, BrowserSiteSound::On);
    }

    #[core::prelude::v1::test]
    fn validates_permission_requests_decisions_and_states() {
        let requests = as_browser_permission_requests(&json!([{
            "requestId": "r1", "browserId": "b1", "origin": "https://a.com",
            "permissions": ["camera", "microphone"]
        }]))
        .unwrap();
        assert_eq!(requests[0].permissions.len(), 2);
        assert!(as_browser_permission_requests(&json!([{
            "requestId": "r1", "browserId": "b1", "origin": "https://a.com", "permissions": []
        }]))
        .is_none());
        assert_eq!(
            as_browser_permission_decision(&json!({"requestId": "r1", "decision": "allow-always"})),
            Some(("r1".to_string(), BrowserPermissionDecision::AllowAlways))
        );
        assert!(as_browser_permission_decision(&json!({
            "requestId": "r1", "decision": "block", "x": 1
        }))
        .is_none());
        assert_eq!(
            as_browser_system_permission_states(&json!(["camera", "camera", "midi"])).unwrap(),
            vec![BrowserSitePermission::Camera, BrowserSitePermission::Midi]
        );
        assert!(as_browser_system_permission_states(&json!(["camera", "nope"])).is_none());
    }
}