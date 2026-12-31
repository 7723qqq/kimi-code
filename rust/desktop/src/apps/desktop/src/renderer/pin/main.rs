//! Port of `apps/desktop/src/renderer/pin/main.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/pin/main.ts";
pub const TS_LINES: usize = 15;
pub const MOUNT_SELECTOR: &str = "#app";

pub trait PinRendererHost {
    fn create_app(&mut self, component: &str);
    fn set_document_title(&mut self, title: &str);
    fn use_i18n(&mut self, locale: &str);
    fn provide_icon_resolver(&mut self, resolve: impl Fn(&str) -> Option<String> + 'static);
    fn mount(&mut self, selector: &str);
}

#[derive(Default)]
pub struct DesktopPinRendererHost {
    pub component: Option<String>,
    pub title: Option<String>,
    pub locale: Option<String>,
    pub mounted_selector: Option<String>,
    resolver: Option<Box<dyn Fn(&str) -> Option<String>>>,
}

impl PinRendererHost for DesktopPinRendererHost {
    fn create_app(&mut self, component: &str) { self.component = Some(component.to_string()); }
    fn set_document_title(&mut self, title: &str) { self.title = Some(title.to_string()); }
    fn use_i18n(&mut self, locale: &str) { self.locale = Some(locale.to_string()); }
    fn provide_icon_resolver(&mut self, resolve: impl Fn(&str) -> Option<String> + 'static) {
        self.resolver = Some(Box::new(resolve));
    }
    fn mount(&mut self, selector: &str) { self.mounted_selector = Some(selector.to_string()); }
}

pub fn pin_locale(search: &str) -> &'static str {
    let query = search.strip_prefix('?').unwrap_or(search);
    if query.split('&').any(|part| part == "locale=zh") { "zh" } else { "en" }
}

pub fn icon_resolver(name: &str) -> Option<String> {
    Some(format!("icon:{name}"))
}

pub fn boot_pinned_screenshot(host: &mut impl PinRendererHost, search: &str) -> (String, &'static str) {
    host.create_app("PinnedScreenshot");
    let locale = pin_locale(search);
    let i18n = create_default_kimi_i18n(Some(locale));
    let title = i18n.t("screenshot.pin.windowTitle", None);
    host.set_document_title(&title);
    host.use_i18n(locale);
    host.provide_icon_resolver(icon_resolver);
    host.mount(MOUNT_SELECTOR);
    (title, locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_locale_and_boots_pin() {
        assert_eq!(pin_locale(""), "en");
        assert_eq!(pin_locale("?locale=zh"), "zh");
        assert_eq!(pin_locale("locale=zh&x=1"), "zh");
        assert_eq!(pin_locale("locale=en"), "en");
        #[derive(Default)]
        struct Host { calls: Vec<String> }
        impl PinRendererHost for Host {
            fn create_app(&mut self, c: &str) { self.calls.push(format!("app:{c}")); }
            fn set_document_title(&mut self, _: &str) { self.calls.push("title".into()); }
            fn use_i18n(&mut self, l: &str) { self.calls.push(format!("i18n:{l}")); }
            fn provide_icon_resolver(&mut self, resolve: impl Fn(&str) -> Option<String> + 'static) {
                assert_eq!(resolve("pin"), Some("icon:pin".into()));
                self.calls.push("icons".into());
            }
            fn mount(&mut self, s: &str) { self.calls.push(format!("mount:{s}")); }
        }
        let mut host = Host::default();
        let (title, locale) = boot_pinned_screenshot(&mut host, "locale=zh");
        assert_eq!(locale, "zh");
        assert!(!title.is_empty());
        assert_eq!(host.calls, vec!["app:PinnedScreenshot", "title", "i18n:zh", "icons", "mount:#app"]);
    }
}