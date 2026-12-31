//! Port of `apps/desktop/src/renderer/screenshot/main.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/main.ts";
pub const TS_LINES: usize = 14;
pub const MOUNT_SELECTOR: &str = "#app";

pub trait ScreenshotRendererHost {
    fn create_app(&mut self, component: &str);
    fn set_document_title(&mut self, title: &str);
    fn use_i18n(&mut self, locale: &str);
    fn provide_icon_resolver(&mut self, resolve: impl Fn(&str) -> Option<String> + 'static);
    fn mount(&mut self, selector: &str);
}

#[derive(Default)]
pub struct DesktopScreenshotRendererHost {
    pub component: Option<String>,
    pub title: Option<String>,
    pub locale: Option<String>,
    pub mounted_selector: Option<String>,
    resolver: Option<Box<dyn Fn(&str) -> Option<String>>>,
}

impl ScreenshotRendererHost for DesktopScreenshotRendererHost {
    fn create_app(&mut self, component: &str) { self.component = Some(component.to_string()); }
    fn set_document_title(&mut self, title: &str) { self.title = Some(title.to_string()); }
    fn use_i18n(&mut self, locale: &str) { self.locale = Some(locale.to_string()); }
    fn provide_icon_resolver(&mut self, resolve: impl Fn(&str) -> Option<String> + 'static) {
        self.resolver = Some(Box::new(resolve));
    }
    fn mount(&mut self, selector: &str) { self.mounted_selector = Some(selector.to_string()); }
}

pub fn icon_resolver(name: &str) -> Option<String> {
    Some(format!("icon:{name}"))
}

pub fn boot_screenshot_overlay(host: &mut impl ScreenshotRendererHost) -> String {
    host.create_app("ScreenshotOverlay");
    let i18n = create_default_kimi_i18n(None);
    let title = i18n.t("screenshot.overlay.windowTitle", None);
    host.set_document_title(&title);
    host.use_i18n("en");
    host.provide_icon_resolver(icon_resolver);
    host.mount(MOUNT_SELECTOR);
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn boots_overlay_with_title_i18n_and_icon_resolver() {
        #[derive(Default)]
        struct Host { calls: Vec<String>, title: String }
        impl ScreenshotRendererHost for Host {
            fn create_app(&mut self, c: &str) { self.calls.push(format!("app:{c}")); }
            fn set_document_title(&mut self, t: &str) { self.title = t.to_string(); self.calls.push("title".into()); }
            fn use_i18n(&mut self, l: &str) { self.calls.push(format!("i18n:{l}")); }
            fn provide_icon_resolver(&mut self, resolve: impl Fn(&str) -> Option<String> + 'static) {
                assert_eq!(resolve("close"), Some("icon:close".into()));
                self.calls.push("icons".into());
            }
            fn mount(&mut self, s: &str) { self.calls.push(format!("mount:{s}")); }
        }
        let mut host = Host::default();
        let title = boot_screenshot_overlay(&mut host);
        assert!(!title.is_empty());
        assert_eq!(host.calls, vec!["app:ScreenshotOverlay", "title", "i18n:en", "icons", "mount:#app"]);
    }
}