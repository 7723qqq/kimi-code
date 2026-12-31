//! Browser site permission settings panel.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserSitesPanel.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::main::browser::browser_sites::{
    get_browser_site, get_browser_sites, update_browser_site_autoplay,
    update_browser_site_permission, update_browser_site_sound, BrowserCookie,
    BrowserSitesCookieJar,
};
use crate::apps::desktop::src::shared::browser_autoplay::BrowserSiteAutoplay;
use crate::apps::desktop::src::shared::browser_sites::{
    browser_site_origin, BrowserSiteInfo, BrowserSitePermission,
    BrowserSiteRecord, BrowserSiteSetting, BROWSER_SITE_PERMISSIONS,
};
use crate::prelude::*;
use super::BrowserDeviceToolbar::browser_t;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserSitesPanel.vue";
pub const TS_LINES: usize = 150;

pub const TS_FUNCTIONS: &[&str] = &["visibleSites"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Default)]
pub struct EmptyBrowserCookieJar;

impl BrowserSitesCookieJar for EmptyBrowserCookieJar {
    fn get_cookies(&mut self) -> Result<Vec<BrowserCookie>, String> {
        Ok(Vec::new())
    }
    fn remove_cookie(&mut self, _url: &str, _name: &str) -> Result<(), String> {
        Ok(())
    }
    fn clear_data(&mut self, _origins: &[String], _data_types: &[&str], _origin_matching_mode: &str) -> Result<(), String> {
        Ok(())
    }
    fn clear_storage_data(&mut self, _origin: &str, _storages: &[&str]) -> Result<(), String> {
        Ok(())
    }
}

pub fn visible_browser_sites(sites: &[BrowserSiteInfo], query: &str) -> Vec<BrowserSiteInfo> {
    let needle = query.trim().to_lowercase();
    let mut out: Vec<BrowserSiteInfo> = sites
        .iter()
        .filter(|site| needle.is_empty() || site.site.origin.to_lowercase().contains(&needle))
        .cloned()
        .collect();
    out.sort_by(|a, b| a.site.origin.cmp(&b.site.origin));
    out
}

pub fn browser_site_info_list() -> Result<Vec<BrowserSiteInfo>, String> {
    let mut jar = EmptyBrowserCookieJar;
    get_browser_sites(&mut jar)
}

pub fn browser_site_info(origin: &str) -> Result<BrowserSiteInfo, String> {
    let mut jar = EmptyBrowserCookieJar;
    get_browser_site(origin, &mut jar)
}

pub fn set_browser_site_permission(
    origin: &str,
    permission: BrowserSitePermission,
    setting: BrowserSiteSetting,
) -> Result<BrowserSiteInfo, String> {
    let mut jar = EmptyBrowserCookieJar;
    update_browser_site_permission(origin, permission, setting, &mut jar)
}

pub fn set_browser_site_autoplay(origin: &str, setting: BrowserSiteAutoplay) -> Result<BrowserSiteInfo, String> {
    let mut jar = EmptyBrowserCookieJar;
    update_browser_site_autoplay(origin, setting, &mut jar)
}

pub fn set_browser_site_sound(origin: &str, setting: crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound) -> Result<BrowserSiteInfo, String> {
    let mut jar = EmptyBrowserCookieJar;
    update_browser_site_sound(origin, setting, &mut jar)
}

pub fn browser_site_permission_label(locale: Locale, permission: &str) -> String {
    browser_t(locale, &format!("browser.sites.permissions.{permission}"))
}

pub fn browser_site_state_label(locale: Locale, state: &str) -> String {
    match state {
        "default" | "on" | "muted" => browser_t(locale, &format!("browser.sites.soundStates.{state}")),
        "allow" | "block" | "ask" => browser_t(locale, &format!("browser.sites.states.{state}")),
        other => other.to_string(),
    }
}

const PERMISSION_CYCLE: [&str; 3] = ["ask", "allow", "block"];
const AUTOPLAY_CYCLE: [&str; 3] = ["default", "allow", "block"];
const SOUND_CYCLE: [&str; 3] = ["default", "on", "muted"];

fn next_cycle(current: &str, options: &[&str]) -> String {
    let index = options.iter().position(|value| *value == current).unwrap_or(0);
    options[(index + 1) % options.len()].to_string()
}

impl Desktop {
    pub fn browser_sites_refresh(&mut self, cx: &mut Context<Self>) -> Vec<BrowserSiteInfo> {
        match browser_site_info_list() {
            Ok(sites) => {
                self.browser_site_error.clear();
                sites
            }
            Err(error) => {
                self.browser_site_error = browser_t(self.locale(), "browser.sites.failed");
                let _ = error;
                Vec::new()
            }
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Vec<BrowserSiteInfo> {
        self.browser_sites_refresh(cx)
    }
}

pub fn set_permission(
    origin: &str,
    permission: BrowserSitePermission,
    setting: BrowserSiteSetting,
) -> Result<BrowserSiteInfo, String> {
    set_browser_site_permission(origin, permission, setting)
}

pub fn set_autoplay(
    origin: &str,
    setting: BrowserSiteAutoplay,
) -> Result<BrowserSiteInfo, String> {
    set_browser_site_autoplay(origin, setting)
}

pub fn set_sound(
    origin: &str,
    setting: crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound,
) -> Result<BrowserSiteInfo, String> {
    set_browser_site_sound(origin, setting)
}

impl Desktop {

    pub fn browser_sites_panel(&mut self, th: Theme, cx: &mut Context<Self>) -> AnyElement {
        let sites = match browser_site_info_list() {
            Ok(sites) => {
                self.browser_site_error.clear();
                sites
            }
            Err(_) => {
                if self.browser_site_error.is_empty() {
                    self.browser_site_error = browser_t(self.locale(), "browser.sites.failed");
                }
                Vec::new()
            }
        };
        let loc = self.locale();
        let mut col = div().flex().flex_col().gap_2().w_full();
        if !self.browser_site_error.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.danger)
                    .child(self.browser_site_error.clone()),
            );
        }
        if let Some(origin) = self.browser_site_selected.clone() {
            let site = sites
                .iter()
                .find(|site| site.site.origin == origin)
                .cloned()
                .unwrap_or_else(|| BrowserSiteInfo {
                    site: BrowserSiteRecord {
                        origin: origin.clone(),
                        last_visited_at: 0.0,
                        permissions: Default::default(),
                        autoplay: None,
                        sound: None,
                    },
                    cookie_count: 0,
                });
            let back_origin = origin.clone();
            col = col.child(
                div()
                    .id("browser-site-back")
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .border(px(1.))
                    .border_color(th.line)
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(browser_t(loc, "browser.sites.backToList"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let _ = &back_origin;
                            this.browser_site_selected = None;
                            this.browser_site_clear_confirm = false;
                            cx.notify();
                        }),
                    ),
            );
            col = col.child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.text)
                    .child(origin.clone()),
            );
            let autoplay_current = site
                .site
                .autoplay
                .map(|value| value.as_str().to_string())
                .unwrap_or_else(|| "default".to_string());
            let sound_current = site
                .site
                .sound
                .map(|value| value.as_str().to_string())
                .unwrap_or_else(|| "default".to_string());
            let row = |id: &'static str, label: String, value: String, cx: &mut Context<Self>| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .border(px(1.))
                    .border_color(th.line)
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(div().text_size(px(12.)).text_color(th.text).child(label))
                    .child(div().text_size(px(12.)).text_color(th.muted).child(value))
            };
            {
                let current = autoplay_current.clone();
                let origin_c = origin.clone();
                col = col.child(
                    row(
                        "browser-site-autoplay",
                        browser_t(loc, "browser.sites.autoplay"),
                        browser_site_state_label(loc, &current),
                        cx,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let next = next_cycle(&current, &AUTOPLAY_CYCLE);
                            if let Some(setting) = parse_autoplay(&next) {
                                let _ = set_browser_site_autoplay(&origin_c, setting);
                            }
                            cx.notify();
                        }),
                    ),
                );
            }
            {
                let current = sound_current.clone();
                let origin_c = origin.clone();
                col = col.child(
                    row(
                        "browser-site-sound",
                        browser_t(loc, "browser.sites.sound"),
                        browser_site_state_label(loc, &current),
                        cx,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let next = next_cycle(&current, &SOUND_CYCLE);
                            if let Some(setting) = parse_sound(&next) {
                                let _ = set_browser_site_sound(&origin_c, setting);
                            }
                            cx.notify();
                        }),
                    ),
                );
            }
            for (index, permission_str) in BROWSER_SITE_PERMISSIONS.iter().enumerate() {
                let permission = match BrowserSitePermission::parse(permission_str) {
                    Some(value) => value,
                    None => continue,
                };
                let current = site
                    .site
                    .permissions
                    .get(&permission)
                    .map(|setting| setting.as_str().to_string())
                    .unwrap_or_else(|| "ask".to_string());
                let origin_c = origin.clone();
                col = col.child(
                    row(
                        "browser-site-permission",
                        browser_site_permission_label(loc, permission_str),
                        browser_site_state_label(loc, &current),
                        cx,
                    )
                    .id(("browser-site-permission", index))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let next = next_cycle(&current, &PERMISSION_CYCLE);
                            if let Some(setting) = BrowserSiteSetting::parse(&next) {
                                let _ = set_browser_site_permission(&origin_c, permission, setting);
                            }
                            cx.notify();
                        }),
                    ),
                );
            }
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(browser_t(loc, "browser.sites.cookies").replace("{count}", &site.cookie_count.to_string())),
            );
            if self.browser_site_clear_confirm {
                col = col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .child(browser_t(loc, "browser.sites.clearMessage").replace("{origin}", &origin)),
                );
                let origin_c = origin.clone();
                col = col.child(
                    div()
                        .id("browser-site-clear-confirm")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.danger)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .child(browser_t(loc, "browser.sites.deleteData"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _w, cx| {
                                let _ = crate::apps::desktop::src::main::browser::browser_sites::clear_browser_site_storage(
                                    &origin_c,
                                    &mut EmptyBrowserCookieJar,
                                );
                                this.browser_site_clear_confirm = false;
                                cx.notify();
                            }),
                        ),
                );
                col = col.child(
                    div()
                        .id("browser-site-clear-cancel")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.muted)
                        .child(browser_t(loc, "common.cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.browser_site_clear_confirm = false;
                                cx.notify();
                            }),
                        ),
                );
            } else {
                col = col.child(
                    div()
                        .id("browser-site-clear-ask")
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .border(px(1.))
                        .border_color(th.line)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(th.danger)
                        .child(browser_t(loc, "browser.sites.deleteData"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _ev, _w, cx| {
                                this.browser_site_clear_confirm = true;
                                cx.notify();
                            }),
                        ),
                );
            }
            return col.into_any_element();
        }
        let query = self.browser_site_query_in.read(cx).value().to_string();
        col = col.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line_strong)
                .px(px(8.))
                .py(px(4.))
                .child(
                    Textarea::new(&self.browser_site_query_in)
                        .appearance(false)
                        .bordered(false)
                        .w_full(),
                ),
        );
        let visible = visible_browser_sites(&sites, &query);
        if sites.is_empty() && !query.trim().is_empty() || visible.is_empty() && !sites.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(browser_t(loc, "browser.sites.empty")),
            );
        } else if visible.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(browser_t(loc, "browser.sites.empty")),
            );
        }
        for site in visible {
            let origin = site.site.origin.clone();
            col = col.child(
                div()
                    .id(format!("browser-site-row-{origin}"))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|d| d.bg(th.hover))
                    .child(div().text_size(px(12.)).text_color(th.text).child(origin.clone()))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(browser_t(loc, "browser.sites.cookies").replace("{count}", &site.cookie_count.to_string())),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            this.browser_site_selected = Some(origin.clone());
                            this.browser_site_clear_confirm = false;
                            cx.notify();
                        }),
                    ),
            );
        }
        col.into_any_element()
    }
}

fn parse_autoplay(value: &str) -> Option<BrowserSiteAutoplay> {
    match value {
        "default" => Some(BrowserSiteAutoplay::Default),
        "allow" => Some(BrowserSiteAutoplay::Allow),
        "block" => Some(BrowserSiteAutoplay::Block),
        _ => None,
    }
}

fn parse_sound(value: &str) -> Option<crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound> {
    use crate::apps::desktop::src::shared::browser_sound::BrowserSiteSound;
    match value {
        "default" => Some(BrowserSiteSound::Default),
        "on" => Some(BrowserSiteSound::On),
        "muted" => Some(BrowserSiteSound::Muted),
        _ => None,
    }
}

pub fn visible_sites(sites: &[Value], query: &str) -> Vec<Value> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return sites.to_vec();
    }
    sites
        .iter()
        .filter(|site| {
            let origin = site.get("origin").and_then(Value::as_str).unwrap_or("");
            let title = site.get("title").and_then(Value::as_str).unwrap_or("");
            origin.to_ascii_lowercase().contains(&q) || title.to_ascii_lowercase().contains(&q)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(origin: &str, cookies: u64) -> BrowserSiteInfo {
        BrowserSiteInfo {
            site: BrowserSiteRecord {
                origin: origin.to_string(),
                last_visited_at: 0.0,
                permissions: Default::default(),
                autoplay: None,
                sound: None,
            },
            cookie_count: cookies,
        }
    }

    #[core::prelude::v1::test]
    fn filters_and_sorts_sites() {
        let sites = vec![info("https://b.example", 2), info("https://a.example", 1)];
        let all = visible_browser_sites(&sites, "  ");
        assert_eq!(all.iter().map(|s| s.site.origin.as_str()).collect::<Vec<_>>(), vec!["https://a.example", "https://b.example"]);
        let filtered = visible_browser_sites(&sites, "B.EXAMPLE");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].cookie_count, 2);
    }

    #[core::prelude::v1::test]
    fn cycles_permission_autoplay_and_sound_values() {
        assert_eq!(next_cycle("ask", &PERMISSION_CYCLE), "allow");
        assert_eq!(next_cycle("block", &PERMISSION_CYCLE), "ask");
        assert_eq!(next_cycle("default", &AUTOPLAY_CYCLE), "allow");
        assert_eq!(next_cycle("muted", &SOUND_CYCLE), "default");
        assert_eq!(parse_autoplay("block"), Some(BrowserSiteAutoplay::Block));
        assert!(parse_sound("bad").is_none());
        let state = browser_site_state_label(Locale::En, "allow");
        assert!(!state.is_empty());
    }
}
