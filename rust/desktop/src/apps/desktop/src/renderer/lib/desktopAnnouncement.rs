//! Port of `apps/desktop/src/renderer/lib/desktopAnnouncement.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::product::src::resource_configs::common::desktop_announcement::{
    DesktopAnnouncement, DesktopAnnouncementButton, DesktopAnnouncementMedia, DesktopAnnouncementText,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/desktopAnnouncement.ts";
pub const TS_LINES: usize = 68;

pub const TS_FUNCTIONS: &[&str] = &["announcementText", "visibleAnnouncementButtons", "preloadAnnouncementMedia"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MEDIA_PRELOAD_TIMEOUT_MS: f64 = 10_000.0;

fn preferred<'a>(primary: &'a Option<String>, fallback: &'a Option<String>) -> &'a str {
    primary
        .as_deref()
        .filter(|text| !text.is_empty())
        .or_else(|| fallback.as_deref().filter(|text| !text.is_empty()))
        .unwrap_or("")
}

pub fn announcement_text(text: &DesktopAnnouncementText, locale: &str) -> String {
    let prefer_zh = locale.to_lowercase().starts_with("zh");
    if prefer_zh {
        preferred(&text.zh, &text.en).to_string()
    } else {
        preferred(&text.en, &text.zh).to_string()
    }
}

fn is_supported_button(button: &DesktopAnnouncementButton, can_open_internal_page: &mut dyn FnMut(&str) -> bool) -> bool {
    if button.action == "close" {
        return true;
    }
    let Some(link) = button.link.as_deref() else { return false };
    if button.action == "link" {
        return true;
    }
    button.action == "internal_page" && can_open_internal_page(link)
}

pub fn visible_announcement_buttons(
    announcement: &DesktopAnnouncement,
    mut can_open_internal_page: impl FnMut(&str) -> bool,
) -> Vec<DesktopAnnouncementButton> {
    let mut buttons: Vec<DesktopAnnouncementButton> = announcement
        .buttons
        .iter()
        .filter(|button| is_supported_button(button, &mut can_open_internal_page))
        .cloned()
        .collect();
    buttons.sort_by_key(|button| if button.role == "plain" { 0 } else { 1 });
    buttons
}

/// Model of the DOM `Image` / `<video>` preload with timeout. The loader
/// receives `(media type, url, timeout ms)` and returns `Some(loaded)` for a
/// load/error event, or `None` when the timeout fires first.
pub type AnnouncementMediaLoader<'a> = dyn FnMut(&str, &str, f64) -> Option<bool> + 'a;

pub fn preload_announcement_media(
    media: &DesktopAnnouncementMedia,
    timeout_ms: f64,
    loader: &mut AnnouncementMediaLoader<'_>,
) -> bool {
    matches!(loader(&media.r#type, &media.url, timeout_ms), Some(true))
}

pub fn preload_announcement_media_default(
    media: &DesktopAnnouncementMedia,
    loader: &mut AnnouncementMediaLoader<'_>,
) -> bool {
    preload_announcement_media(media, MEDIA_PRELOAD_TIMEOUT_MS, loader)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announcement(buttons: Vec<DesktopAnnouncementButton>) -> DesktopAnnouncement {
        DesktopAnnouncement {
            popup_id: "popup-1".into(),
            size: "large".into(),
            media: DesktopAnnouncementMedia { r#type: "video".into(), url: "https://cdn.example.com/popup.mp4".into() },
            title: DesktopAnnouncementText { zh: Some("新版本上线".into()), en: Some("Desktop Release".into()) },
            maintext: DesktopAnnouncementText { zh: Some("桌面端新能力".into()), en: Some("New desktop features".into()) },
            buttons,
        }
    }

    fn button(role: &str, action: &str, link: Option<&str>) -> DesktopAnnouncementButton {
        DesktopAnnouncementButton {
            role: role.into(),
            action: action.into(),
            text: DesktopAnnouncementText { zh: None, en: Some("Label".into()) },
            link: link.map(str::to_string),
        }
    }

    #[core::prelude::v1::test]
    fn picks_locale_text_with_fallback() {
        let text = DesktopAnnouncementText { zh: Some("中文".into()), en: Some("English".into()) };
        assert_eq!(announcement_text(&text, "zh-CN"), "中文");
        assert_eq!(announcement_text(&text, "en"), "English");
        assert_eq!(announcement_text(&DesktopAnnouncementText { zh: Some("中文".into()), en: None }, "en"), "中文");
        assert_eq!(announcement_text(&DesktopAnnouncementText { zh: None, en: Some("English".into()) }, "zh"), "English");
    }

    #[core::prelude::v1::test]
    fn filters_and_orders_visible_buttons() {
        let value = announcement(vec![
            button("primary", "link", Some("https://example.com/code")),
            button("plain", "close", None),
        ]);
        let visible_buttons = visible_announcement_buttons(&value, |_| true);
        let visible: Vec<&str> = visible_buttons.iter().map(|b| b.action.as_str()).collect();
        assert_eq!(visible, vec!["close", "link"]);

        let mixed = announcement(vec![
            button("plain", "internal_page", Some("auth/login")),
            button("plain", "internal_page", Some("settings/unknown")),
            button("plain", "open_settings", None),
            button("plain", "link", None),
            button("plain", "close", None),
            button("primary", "internal_page", Some("settings/account")),
        ]);
        let visible: Vec<(String, Option<String>)> = visible_announcement_buttons(&mixed, |link| link == "settings/account")
            .into_iter()
            .map(|b| (b.action, b.link))
            .collect();
        assert_eq!(
            visible,
            vec![
                ("close".to_string(), None),
                ("internal_page".to_string(), Some("settings/account".to_string())),
            ]
        );
    }

    #[core::prelude::v1::test]
    fn preloads_media_with_timeout_semantics() {
        let media = DesktopAnnouncementMedia { r#type: "image".into(), url: "https://cdn.example.com/a.png".into() };
        let mut loaded = |kind: &str, url: &str, timeout: f64| {
            assert_eq!(kind, "image");
            assert_eq!(url, "https://cdn.example.com/a.png");
            assert_eq!(timeout, MEDIA_PRELOAD_TIMEOUT_MS);
            Some(true)
        };
        assert!(preload_announcement_media_default(&media, &mut loaded));
        let mut failed = |_: &str, _: &str, _: f64| Some(false);
        assert!(!preload_announcement_media_default(&media, &mut failed));
        let mut timed_out = |_: &str, _: &str, timeout: f64| {
            assert_eq!(timeout, 50.0);
            None
        };
        assert!(!preload_announcement_media(&media, 50.0, &mut timed_out));
    }
}
