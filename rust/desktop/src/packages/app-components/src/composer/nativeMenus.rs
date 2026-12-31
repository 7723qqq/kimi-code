//! Port of `packages/app-components/src/composer/nativeMenus.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/nativeMenus.ts";
pub const TS_LINES: usize = 32;
pub const COMPOSER_NATIVE_MENU_HOST_KEY: &str = "symbol:composer-native-menu-host";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerNativeMenu {
    pub available: bool,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuRegistration {
    pub id: String,
    pub width: u32,
    pub max_height: Option<u32>,
    pub auto_width: bool,
    pub placement: String,
    pub submit_on_ctrl_enter: bool,
    pub items: Vec<Value>,
    pub model_menu: Option<Value>,
    pub footer_start: Option<i64>,
}

pub trait ComposerNativeMenuHost {
    fn register(&mut self, options: MenuRegistration) -> ComposerNativeMenu;
    fn toggle(&mut self, menu_id: &str, trigger: &str, initial_focus_first_item: bool);
    fn close(&mut self, menu_id: &str);
    fn refresh(&mut self, menu_id: &str);
}

#[derive(Default)]
pub struct DesktopComposerNativeMenuHost {
    pub open_menus: std::collections::BTreeSet<String>,
}

impl ComposerNativeMenuHost for DesktopComposerNativeMenuHost {
    fn register(&mut self, _options: MenuRegistration) -> ComposerNativeMenu {
        ComposerNativeMenu { available: true, open: false }
    }
    fn toggle(&mut self, menu_id: &str, _trigger: &str, _initial_focus_first_item: bool) {
        if !self.open_menus.remove(menu_id) {
            self.open_menus.insert(menu_id.to_string());
        }
    }
    fn close(&mut self, menu_id: &str) { self.open_menus.remove(menu_id); }
    fn refresh(&mut self, _menu_id: &str) {}
}

pub fn validate_registration(options: &MenuRegistration) -> Result<(), &'static str> {
    if options.id.is_empty() {
        return Err("composer-native-menu-id-required");
    }
    if options.placement != "top-start" && options.placement != "top-end" {
        return Err("composer-native-menu-placement-invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        menus: Vec<MenuRegistration>,
        open: bool,
    }
    impl ComposerNativeMenuHost for Host {
        fn register(&mut self, options: MenuRegistration) -> ComposerNativeMenu {
            self.menus.push(options);
            ComposerNativeMenu { available: true, open: false }
        }
        fn toggle(&mut self, _: &str, _: &str, _: bool) { self.open = !self.open; }
        fn close(&mut self, _: &str) { self.open = false; }
        fn refresh(&mut self, _: &str) {}
    }

    #[core::prelude::v1::test]
    fn registers_and_toggles_menu() {
        let mut host = Host { menus: vec![], open: false };
        let reg = MenuRegistration {
            id: "composer".into(),
            width: 280,
            max_height: Some(320),
            auto_width: false,
            placement: "top-start".into(),
            submit_on_ctrl_enter: true,
            items: vec![],
            model_menu: None,
            footer_start: Some(1),
        };
        assert!(validate_registration(&reg).is_ok());
        let menu = host.register(reg);
        assert!(menu.available);
        host.toggle("composer", "trigger", false);
        assert!(host.open);
        host.close("composer");
        assert!(!host.open);
        let mut bad = host.menus[0].clone();
        bad.placement = "bottom".into();
        assert!(validate_registration(&bad).is_err());
        assert_eq!(COMPOSER_NATIVE_MENU_HOST_KEY, "symbol:composer-native-menu-host");
    }
}