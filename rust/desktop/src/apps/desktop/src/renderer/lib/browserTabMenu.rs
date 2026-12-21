//! Port of `apps/desktop/src/renderer/lib/browserTabMenu.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserTabMenu.ts";
pub const TS_LINES: usize = 26;

pub const TS_FUNCTIONS: &[&str] = &["isBrowserTabAction", "browserTabMenuItems"];

pub const BROWSER_TAB_ACTIONS: &[&str] = &[
    "new-right", "reload", "duplicate", "rename", "copy-url", "open-external", "mute",
    "unmute", "fork", "close", "close-others", "close-to-right",
];

#[derive(Clone, Debug, PartialEq)]
pub struct NativeMenuItem {
    pub kind: &'static str,
    pub id: Option<&'static str>,
    pub label: Option<String>,
    pub icon: Option<&'static str>,
    pub disabled: bool,
}

impl NativeMenuItem {
    fn separator() -> Self {
        Self { kind: "separator", id: None, label: None, icon: None, disabled: false }
    }

    fn item(
        id: &'static str,
        label: String,
        icon: &'static str,
        disabled: bool,
    ) -> Self {
        Self { kind: "item", id: Some(id), label: Some(label), icon: Some(icon), disabled }
    }
}

pub fn is_browser_tab_action(value: &str) -> bool {
    BROWSER_TAB_ACTIONS.contains(&value)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserTabMenuOptions {
    pub can_open: bool,
    pub can_fork: bool,
    pub has_url: bool,
    pub has_web_url: bool,
    pub can_copy_url: bool,
    pub muted: bool,
    pub index: i64,
    pub count: i64,
}

pub fn browser_tab_menu_items(
    t: &dyn Fn(&str) -> String,
    o: BrowserTabMenuOptions,
) -> Vec<NativeMenuItem> {
    vec![
        NativeMenuItem::item("new-right", t("browser.tabMenu.newToRight"), "tab-new-right", !o.can_open),
        NativeMenuItem::separator(),
        NativeMenuItem::item("reload", t("browser.reload"), "refresh", !o.has_url),
        NativeMenuItem::item("duplicate", t("browser.tabMenu.duplicate"), "copy", !o.can_open),
        NativeMenuItem::item("rename", t("browser.tabMenu.rename"), "file-edit", false),
        NativeMenuItem::item("copy-url", t("browser.tabMenu.copyUrl"), "link", !o.can_copy_url),
        NativeMenuItem::item("open-external", t("browser.tabMenu.openExternal"), "external-link", !o.has_web_url),
        if o.muted {
            NativeMenuItem::item("unmute", t("browser.tabMenu.unmute"), "volume", false)
        } else {
            NativeMenuItem::item("mute", t("browser.tabMenu.mute"), "volume-off", false)
        },
        NativeMenuItem::separator(),
        NativeMenuItem::item("fork", t("browser.tabMenu.fork"), "git-fork", !o.can_fork),
        NativeMenuItem::separator(),
        NativeMenuItem::item("close", t("browser.tabMenu.close"), "close", false),
        NativeMenuItem::item("close-others", t("browser.tabMenu.closeOthers"), "tab-close-others", o.count <= 1),
        NativeMenuItem::item(
            "close-to-right",
            t("browser.tabMenu.closeToRight"),
            "tab-close-right",
            o.index < 0 || o.index == o.count - 1,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{browser_tab_menu_items, is_browser_tab_action, BrowserTabMenuOptions};

    #[test]
    fn validates_action_names() {
        assert!(is_browser_tab_action("copy-url"));
        assert!(!is_browser_tab_action("close-all"));
    }

    #[test]
    fn builds_items_with_expected_disabled_states() {
        let t = |k: &str| k.to_string();
        let options = BrowserTabMenuOptions {
            can_open: true,
            can_fork: false,
            has_url: false,
            has_web_url: true,
            can_copy_url: false,
            muted: true,
            index: 0,
            count: 2,
        };
        let items = browser_tab_menu_items(&t, options);
        assert_eq!(items.len(), 14);
        assert_eq!(items[0].id, Some("new-right"));
        assert!(items[2].disabled);
        assert_eq!(items[7].id, Some("unmute"));
        assert_eq!(items[11].disabled, false);
        assert_eq!(items[13].disabled, false);
    }
}