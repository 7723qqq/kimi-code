//! Port of `apps/desktop/src/renderer/composables/useDesktopAnnouncement.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::product::src::resource_configs::common::desktop_announcement::{
    parse_desktop_announcement_content, DesktopAnnouncement, DesktopAnnouncementButton,
    DesktopAnnouncementMedia,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useDesktopAnnouncement.ts";
pub const TS_LINES: usize = 68;

pub const TS_FUNCTIONS: &[&str] = &["useDesktopAnnouncement"];

pub const RESOURCE_CONFIG_NAME: &str = "desktop_announcement";

pub trait DesktopAnnouncementHost {
    fn in_business_workspace(&mut self) -> Option<bool>;
    fn fetch_resource_config_item(&mut self, name: &str, client_version: &str) -> Result<Option<Value>, String>;
    fn preload_media(&mut self, media: &DesktopAnnouncementMedia) -> bool;
    fn mark_resource_config_item_shown(&mut self, name: &str, id: &str);
    fn open_external(&mut self, url: &str);
    fn open_internal_page(&mut self, link: &str) -> bool;
    fn track(&mut self, event: &str, properties: &Value);
}

#[derive(Default)]
pub struct DesktopAnnouncementController {
    current: Option<DesktopAnnouncement>,
    ready: Option<(String, DesktopAnnouncement)>,
}

impl DesktopAnnouncementController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> Option<&DesktopAnnouncement> {
        self.current.as_ref()
    }

    pub fn evaluate(
        &mut self,
        enabled: bool,
        client_version: &str,
        host: &mut dyn DesktopAnnouncementHost,
    ) -> bool {
        if !enabled {
            return false;
        }
        if host.in_business_workspace() != Some(false) {
            return false;
        }
        let item = match host.fetch_resource_config_item(RESOURCE_CONFIG_NAME, client_version) {
            Ok(Some(value)) => value,
            _ => return false,
        };
        let Some(id) = item.get("id").and_then(Value::as_str).map(str::to_string) else {
            return false;
        };
        let Some(content) = item.get("content") else { return false };
        let Some(announcement) = parse_desktop_announcement_content(content) else {
            return false;
        };
        if !host.preload_media(&announcement.media) {
            return false;
        }
        self.ready = Some((id, announcement));
        true
    }

    pub fn show(&mut self, host: &mut dyn DesktopAnnouncementHost) {
        let Some((id, announcement)) = self.ready.clone() else { return };
        if self.current.is_some() {
            return;
        }
        self.current = Some(announcement);
        host.mark_resource_config_item_shown(RESOURCE_CONFIG_NAME, &id);
        host.track("desktop_announcement", &json!({ "action": "shown", "announcement_id": id }));
    }

    fn close(&mut self, close_method: &str, host: &mut dyn DesktopAnnouncementHost) {
        let Some(announcement) = self.current.take() else { return };
        host.track(
            "desktop_announcement",
            &json!({
                "action": "close",
                "announcement_id": announcement.popup_id,
                "close_method": close_method,
            }),
        );
    }

    pub fn click_button(&mut self, button: &DesktopAnnouncementButton, host: &mut dyn DesktopAnnouncementHost) {
        let Some(announcement) = self.current.clone() else { return };
        host.track(
            "desktop_announcement",
            &json!({
                "action": "click",
                "announcement_id": announcement.popup_id,
                "button_action": button.action,
            }),
        );
        let internal_link = if button.action == "internal_page" {
            button.link.clone()
        } else {
            None
        };
        if button.action == "link" {
            if let Some(link) = button.link.as_deref() {
                host.open_external(link);
            }
        }
        self.close("button", host);
        if let Some(internal_link) = internal_link {
            let _ = host.open_internal_page(&internal_link);
        }
    }

    pub fn dismiss(&mut self, host: &mut dyn DesktopAnnouncementHost) {
        self.close("dismiss", host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::product::src::resource_configs::common::desktop_announcement::DesktopAnnouncementText;

    fn announcement_json() -> Value {
        json!({
            "popup_id": "popup-1",
            "size": "large",
            "media": { "type": "video", "url": "https://cdn.example.com/popup.mp4" },
            "title": { "zh": "新版本上线", "en": "Desktop Release" },
            "maintext": { "zh": "桌面端新能力", "en": "New desktop features" },
            "buttons": [
                { "role": "primary", "action": "link", "text": { "zh": "立即了解", "en": "Learn More" }, "link": "https://example.com/code" },
                { "role": "plain", "action": "close", "text": { "zh": "稍后再说", "en": "Later" } }
            ]
        })
    }

    struct MockHost {
        business: Option<bool>,
        item: Result<Option<Value>, String>,
        preload: bool,
        preload_calls: usize,
        marked: Vec<(String, String)>,
        opened_external: Vec<String>,
        opened_internal: Vec<String>,
        events: Vec<(String, Value)>,
        sequence: Vec<String>,
    }

    impl Default for MockHost {
        fn default() -> Self {
            Self {
                business: Some(false),
                item: Ok(Some(json!({ "id": "popup-1", "content": announcement_json() }))),
                preload: true,
                preload_calls: 0,
                marked: Vec::new(),
                opened_external: Vec::new(),
                opened_internal: Vec::new(),
                events: Vec::new(),
                sequence: Vec::new(),
            }
        }
    }

    impl DesktopAnnouncementHost for MockHost {
        fn in_business_workspace(&mut self) -> Option<bool> {
            self.business
        }
        fn fetch_resource_config_item(&mut self, name: &str, client_version: &str) -> Result<Option<Value>, String> {
            self.sequence.push(format!("fetch:{name}:{client_version}"));
            self.item.clone()
        }
        fn preload_media(&mut self, media: &DesktopAnnouncementMedia) -> bool {
            self.preload_calls += 1;
            self.sequence.push(format!("preload:{}:{}", media.r#type, media.url));
            self.preload
        }
        fn mark_resource_config_item_shown(&mut self, name: &str, id: &str) {
            self.marked.push((name.to_string(), id.to_string()));
            self.sequence.push(format!("mark:{name}:{id}"));
        }
        fn open_external(&mut self, url: &str) {
            self.opened_external.push(url.to_string());
            self.sequence.push(format!("external:{url}"));
        }
        fn open_internal_page(&mut self, link: &str) -> bool {
            self.opened_internal.push(link.to_string());
            self.sequence.push(format!("internal:{link}"));
            true
        }
        fn track(&mut self, event: &str, properties: &Value) {
            self.events.push((event.to_string(), properties.clone()));
            self.sequence.push(format!("track:{}:{}", properties["action"].as_str().unwrap_or(""), properties["announcement_id"].as_str().unwrap_or("")));
        }
    }

    fn button_from(announcement: &DesktopAnnouncement, index: usize) -> DesktopAnnouncementButton {
        announcement.buttons[index].clone()
    }

    #[core::prelude::v1::test]
    fn evaluates_shows_and_records_impression() {
        let mut host = MockHost::default();
        let mut controller = DesktopAnnouncementController::new();
        assert!(controller.evaluate(true, "1.7.1", &mut host));
        assert!(controller.current().is_none());
        assert_eq!(host.sequence, vec!["fetch:desktop_announcement:1.7.1", "preload:video:https://cdn.example.com/popup.mp4"]);
        controller.show(&mut host);
        let current = controller.current().unwrap().clone();
        assert_eq!(current.popup_id, "popup-1");
        assert_eq!(host.marked, vec![("desktop_announcement".to_string(), "popup-1".to_string())]);
        assert_eq!(host.events[0].0, "desktop_announcement");
        assert_eq!(host.events[0].1, json!({ "action": "shown", "announcement_id": "popup-1" }));
    }

    #[core::prelude::v1::test]
    fn rejects_disabled_missing_failing_and_business_workspace() {
        let mut controller = DesktopAnnouncementController::new();
        let mut host = MockHost::default();
        assert!(!controller.evaluate(false, "1.7.1", &mut host));
        assert!(host.sequence.is_empty());

        let mut host = MockHost { business: Some(true), ..Default::default() };
        assert!(!controller.evaluate(true, "1.7.1", &mut host));
        let mut host = MockHost { business: None, ..Default::default() };
        assert!(!controller.evaluate(true, "1.7.1", &mut host));
        let mut host = MockHost { item: Ok(None), ..Default::default() };
        assert!(!controller.evaluate(true, "1.7.1", &mut host));
        let mut host = MockHost { item: Err("offline".into()), ..Default::default() };
        assert!(!controller.evaluate(true, "1.7.1", &mut host));
        let mut host = MockHost { preload: false, ..Default::default() };
        assert!(!controller.evaluate(true, "1.7.1", &mut host));
        controller.show(&mut host);
        assert!(controller.current().is_none());
    }

    #[core::prelude::v1::test]
    fn link_and_internal_buttons_track_close_and_open() {
        let mut host = MockHost::default();
        let mut controller = DesktopAnnouncementController::new();
        assert!(controller.evaluate(true, "1.7.1", &mut host));
        controller.show(&mut host);
        let current = controller.current().unwrap().clone();
        let link_button = button_from(&current, 0);
        controller.click_button(&link_button, &mut host);
        assert_eq!(host.opened_external, vec!["https://example.com/code"]);
        assert!(controller.current().is_none());
        assert!(host.events.iter().any(|(_, props)| props == &json!({
            "action": "click", "announcement_id": "popup-1", "button_action": "link"
        })));
        assert!(host.events.iter().any(|(_, props)| props == &json!({
            "action": "close", "announcement_id": "popup-1", "close_method": "button"
        })));

        let mut host = MockHost::default();
        let mut controller = DesktopAnnouncementController::new();
        assert!(controller.evaluate(true, "1.7.1", &mut host));
        controller.show(&mut host);
        host.sequence.clear();
        controller.click_button(
            &DesktopAnnouncementButton {
                role: "primary".into(),
                action: "internal_page".into(),
                text: DesktopAnnouncementText { zh: Some("去设置".into()), en: None },
                link: Some("settings/account".into()),
            },
            &mut host,
        );
        assert_eq!(host.opened_internal, vec!["settings/account"]);
        let position = |needle: &str| host.sequence.iter().position(|entry| entry == needle).unwrap();
        assert!(position("track:close:popup-1") < position("internal:settings/account"));
        assert!(controller.current().is_none());
    }

    #[core::prelude::v1::test]
    fn close_button_and_dismiss_clear_the_announcement() {
        let mut host = MockHost::default();
        let mut controller = DesktopAnnouncementController::new();
        assert!(controller.evaluate(true, "1.7.1", &mut host));
        controller.show(&mut host);
        let close = button_from(controller.current().unwrap(), 1);
        controller.click_button(&close, &mut host);
        assert!(controller.current().is_none());

        let mut host = MockHost::default();
        let mut controller = DesktopAnnouncementController::new();
        assert!(controller.evaluate(true, "1.7.1", &mut host));
        controller.show(&mut host);
        controller.dismiss(&mut host);
        assert!(controller.current().is_none());
        assert_eq!(host.events.last().unwrap().1, json!({
            "action": "close", "announcement_id": "popup-1", "close_method": "dismiss"
        }));
    }
}
