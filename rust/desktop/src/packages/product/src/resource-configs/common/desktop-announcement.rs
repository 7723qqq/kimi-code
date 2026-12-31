//! Port of `packages/product/src/resource-configs/common/desktop-announcement.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};

use super::definition::{ResourceConfigDefinition, ResourceConfigItem};
use super::rules::{
    non_empty_string, parse_resource_config_display, parse_resource_config_systems,
    parse_resource_config_time, parse_resource_config_ttl_hours, ResourceConfigDisplay,
};

pub const TS_SOURCE: &str = "packages/product/src/resource-configs/common/desktop-announcement.ts";
pub const TS_LINES: usize = 94;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopAnnouncementText {
    pub zh: Option<String>,
    pub en: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAnnouncementMedia {
    pub r#type: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAnnouncementButton {
    pub role: String,
    pub action: String,
    pub text: DesktopAnnouncementText,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopAnnouncement {
    pub popup_id: String,
    pub size: String,
    pub media: DesktopAnnouncementMedia,
    pub title: DesktopAnnouncementText,
    pub maintext: DesktopAnnouncementText,
    pub buttons: Vec<DesktopAnnouncementButton>,
}

pub fn is_web_url(value: &str) -> bool {
    match url::Url::parse(value) {
        Ok(parsed) => matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some(),
        Err(_) => false,
    }
}

fn parse_text(value: Option<&Value>) -> Option<DesktopAnnouncementText> {
    let obj = value?.as_object()?;
    let zh = match obj.get("zh") {
        None => None,
        Some(v) => Some(v.as_str()?.trim().to_string()),
    };
    let en = match obj.get("en") {
        None => None,
        Some(v) => Some(v.as_str()?.trim().to_string()),
    };
    let has_text = zh.as_deref().is_some_and(|text| !text.is_empty())
        || en.as_deref().is_some_and(|text| !text.is_empty());
    if !has_text {
        return None;
    }
    Some(DesktopAnnouncementText { zh, en })
}

fn parse_button(value: &Value) -> Option<DesktopAnnouncementButton> {
    let obj = value.as_object()?;
    let role = obj.get("role")?.as_str()?;
    if role != "primary" && role != "plain" {
        return None;
    }
    let action = obj.get("action")?.as_str()?;
    if action.is_empty() {
        return None;
    }
    let text = parse_text(obj.get("text"))?;
    let raw_link = match obj.get("link") {
        Some(Value::String(link)) => {
            let trimmed = link.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => None,
    };
    let link = match raw_link {
        Some(link) if action == "link" && !is_web_url(&link) => None,
        other => other,
    };
    Some(DesktopAnnouncementButton {
        role: role.to_string(),
        action: action.to_string(),
        text,
        link,
    })
}

pub fn parse_desktop_announcement_content(raw: &Value) -> Option<DesktopAnnouncement> {
    let obj = raw.as_object()?;
    let popup_id = obj.get("popup_id")?.as_str()?.trim().to_string();
    if popup_id.is_empty() {
        return None;
    }
    let size = obj.get("size")?.as_str()?;
    if size != "small" && size != "large" {
        return None;
    }
    let media_obj = obj.get("media")?.as_object()?;
    let media_type = media_obj.get("type")?.as_str()?;
    if media_type != "image" && media_type != "video" {
        return None;
    }
    let media_url = media_obj.get("url")?.as_str()?;
    if !is_web_url(media_url) {
        return None;
    }
    let title = parse_text(obj.get("title"))?;
    let maintext = parse_text(obj.get("maintext"))?;
    let raw_buttons = obj.get("buttons")?.as_array()?;
    if raw_buttons.is_empty() || raw_buttons.len() > 2 {
        return None;
    }
    let buttons = raw_buttons.iter().map(parse_button).collect::<Option<Vec<_>>>()?;
    Some(DesktopAnnouncement {
        popup_id,
        size: size.to_string(),
        media: DesktopAnnouncementMedia { r#type: media_type.to_string(), url: media_url.to_string() },
        title,
        maintext,
        buttons,
    })
}

fn text_to_value(text: &DesktopAnnouncementText) -> Value {
    let mut obj = Map::new();
    if let Some(zh) = &text.zh {
        obj.insert("zh".into(), Value::String(zh.clone()));
    }
    if let Some(en) = &text.en {
        obj.insert("en".into(), Value::String(en.clone()));
    }
    Value::Object(obj)
}

impl DesktopAnnouncementButton {
    pub fn to_value(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("role".into(), Value::String(self.role.clone()));
        obj.insert("action".into(), Value::String(self.action.clone()));
        obj.insert("text".into(), text_to_value(&self.text));
        if let Some(link) = &self.link {
            obj.insert("link".into(), Value::String(link.clone()));
        }
        Value::Object(obj)
    }
}

impl DesktopAnnouncement {
    pub fn to_value(&self) -> Value {
        json!({
            "popup_id": self.popup_id,
            "size": self.size,
            "media": { "type": self.media.r#type, "url": self.media.url },
            "title": text_to_value(&self.title),
            "maintext": text_to_value(&self.maintext),
            "buttons": self.buttons.iter().map(DesktopAnnouncementButton::to_value).collect::<Vec<_>>(),
        })
    }
}

fn desktop_announcement_items(config: &Value) -> Vec<Value> {
    config
        .as_object()
        .and_then(|obj| obj.get("popups"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn parse_desktop_announcement_item(raw: &Value) -> Option<ResourceConfigItem<DesktopAnnouncement>> {
    if !raw.is_object() {
        return None;
    }
    let content = parse_desktop_announcement_content(raw)?;
    let display = parse_resource_config_display(raw.get("display"));
    let ttl_hours = if display == ResourceConfigDisplay::Cooldown {
        Some(parse_resource_config_ttl_hours(raw.get("display_ttl_hours")))
    } else {
        None
    };
    let rules = super::rules::ResourceConfigRules {
        min_version: non_empty_string(raw.get("min_version")),
        max_version: non_empty_string(raw.get("max_version")),
        exact_version: None,
        systems: parse_resource_config_systems(raw.get("systems")),
        start_time: parse_resource_config_time(raw.get("start_time")),
        end_time: parse_resource_config_time(raw.get("end_time")),
        audience: raw.get("kfc_audience").cloned().unwrap_or(Value::Null),
        display,
        ttl_hours,
    };
    Some(ResourceConfigItem { id: content.popup_id.clone(), rules, content })
}

pub fn desktop_announcement_definition() -> ResourceConfigDefinition<DesktopAnnouncement> {
    ResourceConfigDefinition {
        name: "desktop_announcement",
        client: "desktop",
        select: "first",
        items: desktop_announcement_items,
        parse: parse_desktop_announcement_item,
    }
}

fn is_record(value: &serde_json::Value) -> bool {
    value.is_object()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn popup(overrides: Value) -> Value {
        let mut base = json!({
            "popup_id": "desktop_popup_1",
            "size": "large",
            "media": { "type": "video", "url": "https://cdn.example.com/popup.mp4" },
            "title": { "zh": "新版本上线", "en": "Desktop Release" },
            "maintext": { "zh": "桌面端新能力", "en": "New desktop features" },
            "buttons": [
                { "role": "primary", "action": "link", "text": { "zh": "立即了解", "en": "Learn More" }, "link": "https://example.com/code" },
                { "role": "plain", "action": "close", "text": { "zh": "稍后再说", "en": "Later" } }
            ],
            "display": "cooldown",
            "display_ttl_hours": 24,
            "min_version": "1.0.0",
            "max_version": "",
            "systems": ["mac", "win"],
            "start_time": "",
            "end_time": "",
            "kfc_audience": { "login": "all", "region": "all" }
        });
        if let (Some(base_obj), Some(over_obj)) = (base.as_object_mut(), overrides.as_object()) {
            for (k, v) in over_obj {
                if v.is_null() {
                    base_obj.remove(k);
                } else {
                    base_obj.insert(k.clone(), v.clone());
                }
            }
        }
        base
    }

    #[core::prelude::v1::test]
    fn definition_metadata_and_content_shape() {
        let def = desktop_announcement_definition();
        assert_eq!(def.name, "desktop_announcement");
        assert_eq!(def.client, "desktop");
        assert_eq!(def.select, "first");
        let raw = popup(json!({}));
        let item = def.parse(&raw).unwrap();
        assert_eq!(item.id, "desktop_popup_1");
        assert_eq!(item.rules.display, ResourceConfigDisplay::Cooldown);
        assert_eq!(item.rules.ttl_hours, Some(24.0));
        assert_eq!(item.rules.min_version.as_deref(), Some("1.0.0"));
        assert_eq!(item.rules.systems, Some(vec!["mac".to_string(), "win".to_string()]));
        assert_eq!(item.content.to_value(), raw.get("popups").cloned().unwrap_or_else(|| {
            let mut content = raw.clone();
            if let Some(obj) = content.as_object_mut() {
                for key in ["display", "display_ttl_hours", "min_version", "max_version", "systems", "start_time", "end_time", "kfc_audience"] {
                    obj.remove(key);
                }
            }
            content
        }));
    }

    #[core::prelude::v1::test]
    fn rejects_incomplete_content_and_filters_links() {
        let def = desktop_announcement_definition();
        for raw in [
            popup(json!({ "media": null, "title": { "en": "x" }, "maintext": { "en": "y" }, "buttons": [{ "role": "plain", "action": "close", "text": { "en": "ok" } }] })),
            popup(json!({ "media": { "type": "audio", "url": "https://cdn.example.com/a.mp3" } })),
            popup(json!({ "media": { "type": "image", "url": "not a url" } })),
            popup(json!({ "size": "huge" })),
            popup(json!({ "title": { "zh": " ", "en": "" } })),
            popup(json!({ "maintext": null })),
            popup(json!({ "buttons": [] })),
            popup(json!({ "buttons": [
                { "role": "plain", "action": "close", "text": { "en": "1" } },
                { "role": "plain", "action": "close", "text": { "en": "2" } },
                { "role": "plain", "action": "close", "text": { "en": "3" } }
            ]})),
            popup(json!({ "popup_id": "" })),
        ] {
            assert!(def.parse(&raw).is_none(), "expected reject: {raw}");
        }
        let kept = def.parse(&popup(json!({
            "title": { "en": "Only English" },
            "buttons": [
                { "role": "primary", "action": "internal_page", "text": { "zh": "去设置" }, "link": "settings/account" },
                { "role": "plain", "action": "link", "text": { "zh": "打开" }, "link": "settings/account" }
            ]
        }))).unwrap();
        assert_eq!(kept.content.title, DesktopAnnouncementText { zh: None, en: Some("Only English".into()) });
        assert_eq!(kept.content.buttons[0].link.as_deref(), Some("settings/account"));
        assert_eq!(kept.content.buttons[1].link, None);
    }

    #[core::prelude::v1::test]
    fn reads_popups_array_only() {
        let def = desktop_announcement_definition();
        assert!(def.items(&json!({})).is_empty());
        assert!(def.items(&json!({ "popups": "nope" })).is_empty());
        assert_eq!(def.items(&json!({ "popups": [1, 2] })).len(), 2);
    }
}
