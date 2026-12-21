//! Port of `apps/desktop/src/renderer/browser-overlay.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/browser-overlay.ts";
pub const TS_LINES: usize = 26;
pub const COLOR_SCHEME_KEY: &str = "kimi-web.color-scheme";
pub const FONT_SCALE_KEY: &str = "kimi-web.font-scale";
pub const LOCALE_STORAGE_KEY: &str = "kimi-locale";

pub trait OverlayAppearance {
    fn set_color_scheme(&mut self, value: &str);
    fn set_font_scale(&mut self, value: &str);
}

pub trait BrowserOverlayBootstrap: OverlayAppearance {
    fn init_appearance(&mut self);
    fn set_document_title(&mut self, title: &str);
    fn set_locale(&mut self, locale: &str);
    fn detect_locale(&self) -> String;
    fn register_icon_resolver(&mut self);
    fn mount(&mut self);
}

pub fn handle_overlay_storage_event(
    app: &mut impl BrowserOverlayBootstrap,
    key: Option<&str>,
    new_value: Option<&str>,
) -> bool {
    match (key, new_value) {
        (Some(COLOR_SCHEME_KEY), Some(v)) if matches!(v, "light" | "dark" | "system") => {
            app.set_color_scheme(v);
            true
        }
        (Some(FONT_SCALE_KEY), Some(v)) if matches!(v, "small" | "medium" | "large" | "xlarge") => {
            app.set_font_scale(v);
            true
        }
        (Some(LOCALE_STORAGE_KEY), _) => {
            let locale = app.detect_locale();
            app.set_locale(&locale);
            let i18n = crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n(Some(&locale));
            app.set_document_title(&i18n.t("common.browserOverlayTitle", None));
            true
        }
        _ => false,
    }
}

pub fn bootstrap_browser_overlay(app: &mut impl BrowserOverlayBootstrap) {
    app.init_appearance();
    let locale = crate::packages::app_i18n::src::createKimiI18n::detect();
    app.set_locale(&locale);
    let i18n = crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n(Some(&locale));
    app.set_document_title(&i18n.t("common.browserOverlayTitle", None));
    app.register_icon_resolver();
    app.mount();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct App {
        scheme: Option<String>,
        scale: Option<String>,
        locale: Option<String>,
        title: Option<String>,
        mounted: bool,
    }
    impl OverlayAppearance for App {
        fn set_color_scheme(&mut self, v: &str) { self.scheme = Some(v.into()); }
        fn set_font_scale(&mut self, v: &str) { self.scale = Some(v.into()); }
    }
    impl BrowserOverlayBootstrap for App {
        fn init_appearance(&mut self) {}
        fn set_document_title(&mut self, t: &str) { self.title = Some(t.into()); }
        fn set_locale(&mut self, l: &str) { self.locale = Some(l.into()); }
        fn detect_locale(&self) -> String { "zh".into() }
        fn register_icon_resolver(&mut self) {}
        fn mount(&mut self) { self.mounted = true; }
    }

    #[core::prelude::v1::test]
    fn handles_events_and_bootstraps() {
        let mut app = App::default();
        bootstrap_browser_overlay(&mut app);
        assert_eq!(app.title.as_deref(), Some("Kimi Browser Overlay"));
        assert!(app.mounted);
        assert!(handle_overlay_storage_event(&mut app, Some(COLOR_SCHEME_KEY), Some("light")));
        assert_eq!(app.scheme.as_deref(), Some("light"));
        assert!(handle_overlay_storage_event(&mut app, Some(FONT_SCALE_KEY), Some("small")));
        assert_eq!(app.scale.as_deref(), Some("small"));
        assert!(handle_overlay_storage_event(&mut app, Some(LOCALE_STORAGE_KEY), Some("zh")));
        assert_eq!(app.locale.as_deref(), Some("zh"));
        assert_eq!(app.title.as_deref(), Some("Kimi 浏览器浮层"));
        assert!(!handle_overlay_storage_event(&mut app, Some("x"), Some("y")));
    }
}