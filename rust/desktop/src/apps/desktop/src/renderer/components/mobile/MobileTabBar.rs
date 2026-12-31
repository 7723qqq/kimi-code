//! Port of `apps/desktop/src/renderer/components/mobile/MobileTabBar.vue` (112 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/mobile/MobileTabBar.vue";
pub const TS_LINES: usize = 112;

pub const TS_FUNCTIONS: &[&str] = &["mobileTabItems"];
pub const TS_EXPORTS: &[(&str, &str)] = &[("MobileTabKey", "type")];

pub type MobileTabKey = &'static str;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub modelValue: String,
    pub vertical: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MobileTabItem {
    pub key: MobileTabKey,
    pub icon: &'static str,
    pub label_key: &'static str,
}

pub const MOBILE_TAB_ITEMS: [MobileTabItem; 3] = [
    MobileTabItem { key: "sessions", icon: "message", label_key: "mobile.tabSessions" },
    MobileTabItem { key: "projects", icon: "folder-closed", label_key: "mobile.tabProjects" },
    MobileTabItem { key: "devices", icon: "device-desktop", label_key: "mobile.tabDevices" },
];

pub fn mobile_tab_items() -> &'static [MobileTabItem] {
    &MOBILE_TAB_ITEMS
}

pub fn mobile_tab_bar_el(active_key: &str, locale: Locale, th: Theme) -> Div {
    let mut bar = div()
        .border_t(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(8.))
        .py(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.));
    for item in MOBILE_TAB_ITEMS {
        let active = item.key == active_key;
        bar = bar.child(
            div()
                .flex_1()
                .rounded(px(8.))
                .bg(if active { th.accent_soft } else { th.surface })
                .py(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.))
                .text_color(if active { th.accent } else { th.muted })
                .child(t(locale, item.label_key).to_string()),
        );
    }
    bar
}


use crate::packages::app_i18n::src::i18n::t;

#[derive(Clone, Debug)]
pub struct MobileTabBarState {
    pub model_value: String,
    pub vertical: bool,
    pub locale: Locale,
    pub events: Vec<String>,
}

impl Default for MobileTabBarState {
    fn default() -> Self {
        Self {
            model_value: "sessions".into(),
            vertical: false,
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl MobileTabBarState {
    pub fn items(&self) -> Vec<(MobileTabKey, &'static str, String)> {
        MOBILE_TAB_ITEMS
            .iter()
            .map(|item| {
                (
                    item.key,
                    item.icon,
                    t(self.locale, item.label_key).to_string(),
                )
            })
            .collect()
    }

    pub fn select(&mut self, tab: &str) -> bool {
        if !MOBILE_TAB_ITEMS.iter().any(|item| item.key == tab) {
            return false;
        }
        self.model_value = tab.to_string();
        self.events.push(tab.to_string());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defines_three_mobile_tabs_in_order() {
        let items = mobile_tab_items();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].key, "sessions");
        assert_eq!(items[1].key, "projects");
        assert_eq!(items[2].key, "devices");
    }
}
