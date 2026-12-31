//! Browser site information and per-origin permission menu.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserSiteInfo.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::renderer::components::browser::BrowserSitesPanel::{
    browser_site_info, browser_site_permission_label, browser_site_state_label,
    set_browser_site_autoplay, set_browser_site_permission, set_browser_site_sound,
};
use crate::apps::desktop::src::shared::browser_autoplay::BrowserSiteAutoplay;
use crate::apps::desktop::src::shared::browser_sites::{
    browser_site_origin, BrowserSiteInfo, BrowserSitePermission,
    BrowserSiteSetting, BROWSER_SITE_PERMISSIONS,
};
use crate::apps::desktop::src::shared::browser_overlay::{
    browser_overlay_item, BrowserOverlayEntryData,
};
use crate::prelude::*;
use super::BrowserDeviceToolbar::browser_t;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserSiteInfo.vue";
pub const TS_LINES: usize = 153;

pub const TS_FUNCTIONS: &[&str] = &["toggle", "select"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const PERMISSION_ICON_KEYS: &[(&str, &str)] = &[
    ("location", "map-pin"),
    ("camera", "camera"),
    ("microphone", "microphone"),
    ("notifications", "bell"),
    ("clipboard", "copy"),
    ("clipboardWrite", "copy"),
    ("fullscreen", "expand"),
    ("midi", "music"),
    ("midiSysex", "music"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub url: String,
}

pub fn permission_icon(permission: &str) -> &'static str {
    PERMISSION_ICON_KEYS
        .iter()
        .find(|(key, _)| *key == permission)
        .map(|(_, icon)| *icon)
        .unwrap_or("info")
}

pub fn browser_site_permission_choices(locale: Locale, permission: &str, current: &str) -> BrowserOverlayEntryData {
    let mut options = Vec::new();
    for setting in ["ask", "allow", "block"] {
        options.push((
            format!("{permission}.{setting}"),
            browser_site_state_label(locale, setting),
        ));
    }
    BrowserOverlayEntryData::Choices {
        id: permission.to_string(),
        label: browser_site_permission_label(locale, permission),
        icon: permission_icon(permission).to_string(),
        value: format!("{permission}.{current}"),
        options,
        disabled: false,
        notice: None,
    }
}

pub fn browser_site_autoplay_choices(locale: Locale, state: &str) -> BrowserOverlayEntryData {
    let options = ["default", "allow", "block"]
        .iter()
        .map(|setting| {
            (
                format!("autoplay.{setting}"),
                browser_t(locale, &format!("browser.sites.autoplayStates.{setting}")),
            )
        })
        .collect();
    BrowserOverlayEntryData::Choices {
        id: "autoplay".to_string(),
        label: browser_t(locale, "browser.sites.autoplay"),
        icon: "music".to_string(),
        value: format!("autoplay.{state}"),
        options,
        disabled: false,
        notice: None,
    }
}

pub fn browser_site_sound_choices(locale: Locale, state: &str) -> BrowserOverlayEntryData {
    let options = ["default", "on", "muted"]
        .iter()
        .map(|setting| {
            (
                format!("sound.{setting}"),
                browser_t(locale, &format!("browser.sites.soundStates.{setting}")),
            )
        })
        .collect();
    BrowserOverlayEntryData::Choices {
        id: "sound".to_string(),
        label: browser_t(locale, "browser.sites.sound"),
        icon: "volume".to_string(),
        value: format!("sound.{state}"),
        options,
        disabled: false,
        notice: None,
    }
}

pub fn browser_site_info_items(locale: Locale, site: &BrowserSiteInfo, error: &str) -> Vec<BrowserOverlayEntryData> {
    let mut items = vec![BrowserOverlayEntryData::Section {
        id: "origin".to_string(),
        label: site.site.origin.clone(),
    }];
    items.push(browser_site_autoplay_choices(
        locale,
        site.site.autoplay.map(|v| v.as_str()).unwrap_or("default"),
    ));
    items.push(browser_site_sound_choices(
        locale,
        site.site.sound.map(|v| v.as_str()).unwrap_or("default"),
    ));
    for permission in BROWSER_SITE_PERMISSIONS {
        let Some(parsed) = BrowserSitePermission::parse(permission) else {
            continue;
        };
        let current = site
            .site
            .permissions
            .get(&parsed)
            .map(|setting| setting.as_str())
            .unwrap_or("ask");
        items.push(browser_site_permission_choices(locale, permission, current));
    }
    items.push(BrowserOverlayEntryData::Separator);
    items.push(BrowserOverlayEntryData::Note {
        id: "cookies".to_string(),
        label: browser_t(locale, "browser.sites.cookies").replace("{count}", &site.cookie_count.to_string()),
    });
    if !error.is_empty() {
        items.push(BrowserOverlayEntryData::Note {
            id: "error".to_string(),
            label: error.to_string(),
        });
    }
    let clear_label = browser_t(locale, "browser.sites.deleteData");
    let mut clear = browser_overlay_item("clear", &clear_label, "trash");
    if let BrowserOverlayEntryData::Item { danger, .. } = &mut clear {
        *danger = true;
    }
    items.push(clear);
    let settings_label = browser_t(locale, "browser.sites.title");
    items.push(browser_overlay_item("settings", &settings_label, "settings"));
    items
}

pub fn browser_site_origin_for_url(url: &str) -> Option<String> {
    browser_site_origin(&Value::String(url.to_string()))
}

impl Desktop {
    pub fn browser_active_site_origin(&self) -> Option<String> {
        browser_site_origin_for_url(&self.browser_url)
    }

    pub fn browser_site_info_menu_data(
        &self,
        anchor: (f32, f32, f32, f32),
    ) -> Option<BrowserOverlayMenuData> {
        let origin = self.browser_active_site_origin()?;
        let site = browser_site_info(&origin).ok()?;
        let tab_id = self
            .browser_tabs
            .get(self.browser_active_tab)
            .map(|tab| tab.id.clone())
            .unwrap_or_else(|| "none".to_string());
        Some(BrowserOverlayMenuData {
            menu_id: format!("browser.site.{tab_id}"),
            anchor,
            placement: "bottom-start".to_string(),
            offset: 4.0,
            width: 180.0,
            max_height: None,
            auto_width: true,
            preserve_focus: false,
            initial_focus_first: false,
            items: browser_site_info_items(self.locale(), &site, &self.browser_site_error),
            footer_start: None,
            query: String::new(),
        })
    }

    pub fn browser_site_info_menu_action(&mut self, menu_id: &str, item_id: &str, cx: &mut Context<Self>) -> bool {
        if !menu_id.starts_with("browser.site.") {
            return false;
        }
        let Some(origin) = self.browser_active_site_origin() else {
            return false;
        };
        if item_id == "settings" {
            self.browser_section = "sites".to_string();
            self.browser_site_selected = Some(origin.clone());
            self.open_panel_page(PanelPage::Settings, cx);
            self.settings_section = "browser".to_string();
            self.browser_overlay_close("action", cx);
            cx.notify();
            return true;
        }
        if item_id == "clear" {
            self.browser_site_clear_pending_origin = Some(origin);
            self.browser_overlay_close("action", cx);
            cx.notify();
            return true;
        }
        if let Some((kind, value)) = item_id.split_once('.') {
            let outcome: Result<BrowserSiteInfo, String> = match kind {
                "autoplay" => match value {
                    "default" => set_browser_site_autoplay(&origin, BrowserSiteAutoplay::Default),
                    "allow" => set_browser_site_autoplay(&origin, BrowserSiteAutoplay::Allow),
                    "block" => set_browser_site_autoplay(&origin, BrowserSiteAutoplay::Block),
                    _ => return false,
                },
                "sound" => match value {
                    "default" => set_browser_site_sound(
                        &origin,
                        crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound::Default,
                    ),
                    "on" => set_browser_site_sound(
                        &origin,
                        crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound::On,
                    ),
                    "muted" => set_browser_site_sound(
                        &origin,
                        crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound::Muted,
                    ),
                    _ => return false,
                },
                permission if permission_icon(permission) != "info" => {
                    let Some(permission) = BrowserSitePermission::parse(kind) else {
                        return false;
                    };
                    let Some(setting) = BrowserSiteSetting::parse(value) else {
                        return false;
                    };
                    set_browser_site_permission(&origin, permission, setting)
                }
                _ => return false,
            };
            match outcome {
                Ok(_) => self.browser_site_error.clear(),
                Err(_) => {
                    self.browser_site_error = browser_t(self.locale(), "browser.sites.failed");
                }
            }
            self.browser_site_info_refresh_overlay(cx);
            cx.notify();
            return true;
        }
        false
    }

    pub fn browser_site_info_refresh_overlay(&mut self, cx: &mut Context<Self>) {
        let Some((_, BrowserOverlayConfigData::Menu { menu_id, anchor, .. })) = browser_overlay_current() else {
            return;
        };
        if !menu_id.starts_with("browser.site.") {
            return;
        }
        let Some(data) = self.browser_site_info_menu_data(anchor) else {
            return;
        };
        browser_overlay_set(
            browser_overlay_cfg_menu(data),
            self.theme_scheme.clone(),
            self.locale(),
        );
        self.browser_overlay_refresh_window(cx);
    }

    pub fn browser_site_info_button_el(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.browser_active_site_origin().is_some();
        div()
            .id("browser-site-info")
            .w(px(24.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .when(enabled, |d| d.cursor_pointer().hover(|h| h.bg(th.hover)))
            .when(!enabled, |d| d.opacity(0.4))
            .text_size(px(13.))
            .text_color(th.muted)
            .child("ⓘ")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if this.browser_active_site_origin().is_none() {
                        return;
                    }
                    let pos = ev.position;
                    let anchor = (f32::from(pos.x), f32::from(pos.y) + 18.0, 1.0, 1.0);
                    let Some(data) = this.browser_site_info_menu_data(anchor) else {
                        return;
                    };
                    this.browser_overlay_open_menu(data, window, cx);
                }),
            )
            .into_any_element()
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.browser_active_site_origin().is_none() {
            return false;
        }
        let anchor = (0.0, 18.0, 1.0, 1.0);
        let Some(data) = self.browser_site_info_menu_data(anchor) else {
            return false;
        };
        self.browser_overlay_open_menu(data, window, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn site() -> BrowserSiteInfo {
        BrowserSiteInfo {
            site: crate::apps::desktop::src::shared::browser_sites::BrowserSiteRecord {
                origin: "https://example.com".to_string(),
                last_visited_at: 0.0,
                permissions: BTreeMap::new(),
                autoplay: None,
                sound: None,
            },
            cookie_count: 3,
        }
    }

    #[core::prelude::v1::test]
    fn builds_site_menu_choices_and_notes() {
        let items = browser_site_info_items(Locale::En, &site(), "");
        assert!(matches!(&items[0], BrowserOverlayEntryData::Section { label, .. } if label == "https://example.com"));
        assert!(items.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Choices { id, value, .. } if id == "autoplay" && value == "autoplay.default")));
        assert!(items.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Choices { id, .. } if id == "camera")));
        assert!(items.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Note { id, label } if id == "cookies" && label.contains('3'))));
        let with_error = browser_site_info_items(Locale::En, &site(), "failed");
        assert!(with_error.iter().any(|entry| matches!(entry, BrowserOverlayEntryData::Note { id, .. } if id == "error")));
    }

    #[core::prelude::v1::test]
    fn resolves_site_origins_and_icons() {
        assert_eq!(browser_site_origin_for_url("https://example.com/a/b").as_deref(), Some("https://example.com"));
        assert!(browser_site_origin_for_url("about:blank").is_none());
        assert_eq!(permission_icon("camera"), "camera");
        assert_eq!(permission_icon("unknown"), "info");
        let title = browser_t(Locale::En, "browser.sites.title");
        assert!(!title.is_empty());
    }
}
