//! Port of `apps/desktop/src/renderer/lib/browserDeviceMenu.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::shared::browser_device::BROWSER_DEVICE_PROFILES;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserDeviceMenu.ts";
pub const TS_LINES: usize = 47;

pub const PROFILE_LABEL_KEYS: &[(&str, &str)] = &[
    ("iphone-duo-inner", "browser.device.iphoneDuoInner"),
    ("iphone-duo-outer", "browser.device.iphoneDuoOuter"),
    ("responsive", "browser.device.responsive"),
    ("iphone-16", "browser.device.iphone-16"),
    ("iphone-16-pro", "browser.device.iphone-16-pro"),
    ("iphone-16-pro-max", "browser.device.iphone-16-pro-max"),
    ("pixel-8", "browser.device.pixel-8"),
    ("pixel-9", "browser.device.pixel-9"),
    ("desktop-1280", "browser.device.desktop-1280"),
    ("desktop-1440", "browser.device.desktop-1440"),
    ("desktop-1920", "browser.device.desktop-1920"),
    ("iphone-se", "browser.device.iphoneSe"),
    ("iphone-12-pro", "browser.device.iphone12Pro"),
    ("iphone-14-pro", "browser.device.iphone14Pro"),
    ("iphone-14-pro-max", "browser.device.iphone14ProMax"),
    ("pixel-7", "browser.device.pixel7"),
    ("galaxy-s20-ultra", "browser.device.galaxyS20Ultra"),
    ("ipad-mini", "browser.device.ipadMini"),
    ("ipad-pro-13", "browser.device.ipadPro13"),
];

pub const DEVICE_GROUPS: &[(&str, &[&str])] = &[
    ("phones", &["iphone-se", "iphone-12-pro", "iphone-16", "iphone-14-pro-max", "iphone-16-pro", "iphone-16-pro-max", "pixel-7", "pixel-8", "pixel-9", "galaxy-s20-ultra"]),
    ("foldables", &["iphone-duo-outer", "iphone-duo-inner"]),
    ("tablets", &["ipad-mini", "ipad-pro-13"]),
    ("desktops", &["desktop-1280", "desktop-1440", "desktop-1920"]),
];

pub fn profile_label_key(id: &str) -> Option<&'static str> {
    PROFILE_LABEL_KEYS.iter().find(|(k, _)| *k == id).map(|(_, v)| *v)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDeviceMenuItem {
    pub kind: String,
    pub id: String,
    pub label: String,
    pub selected: bool,
    pub metrics: Vec<(String, String)>,
}

pub fn browser_device_menu_items(
    selected: &str,
    t: &impl Fn(&str) -> String,
) -> Vec<BrowserDeviceMenuItem> {
    let selected_id = if selected == "iphone-14-pro" { "iphone-16" } else { selected };
    let mut items = vec![BrowserDeviceMenuItem {
        kind: "item".to_string(),
        id: "responsive".to_string(),
        label: t(profile_label_key("responsive").unwrap_or("")),
        selected: selected_id == "responsive",
        metrics: Vec::new(),
    }];
    for (group_id, profiles) in DEVICE_GROUPS {
        items.push(BrowserDeviceMenuItem {
            kind: "section".to_string(),
            id: (*group_id).to_string(),
            label: t(&format!("browser.device.{group_id}")),
            selected: false,
            metrics: Vec::new(),
        });
        for id in *profiles {
            let profile = BROWSER_DEVICE_PROFILES.iter().find(|p| p.id == *id).expect("profile");
            let (width, height) = if profile.mobile { (profile.width, profile.height) } else { (profile.height, profile.width) };
            items.push(BrowserDeviceMenuItem {
                kind: "item".to_string(),
                id: (*id).to_string(),
                label: t(profile_label_key(id).unwrap_or("")),
                selected: selected_id == *id,
                metrics: vec![
                    (t("browser.device.size"), format!("{width} × {height}")),
                    ("DPR".to_string(), format!("{}", profile.device_scale_factor)),
                ],
            });
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_grouped_menu_items() {
        let t = |k: &str| k.to_string();
        let items = browser_device_menu_items("iphone-14-pro", &t);
        assert_eq!(items[0].id, "responsive");
        assert!(items.iter().any(|i| i.kind == "section" && i.id == "foldables"));
        let iphone = items.iter().find(|i| i.id == "iphone-16").unwrap();
        assert!(iphone.selected);
        assert_eq!(iphone.metrics[0].0, "browser.device.size");
        let desktop = items.iter().find(|i| i.id == "desktop-1280").unwrap();
        assert!(desktop.label == "browser.device.desktop-1280");
        assert!(items.iter().all(|i| i.id != "iphone-14-pro"));
    }
}