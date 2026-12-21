//! Port of `apps/desktop/src/renderer/browser-control.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/browser-control.ts";
pub const TS_LINES: usize = 21;
pub const COLOR_SCHEME_KEY: &str = "kimi-web.color-scheme";
pub const FONT_SCALE_KEY: &str = "kimi-web.font-scale";

pub trait AppearanceTarget {
    fn set_color_scheme(&mut self, value: &str);
    fn set_font_scale(&mut self, value: &str);
}

pub fn handle_storage_event(appearance: &mut impl AppearanceTarget, key: Option<&str>, new_value: Option<&str>) -> bool {
    match (key, new_value) {
        (Some(COLOR_SCHEME_KEY), Some(v)) if matches!(v, "light" | "dark" | "system") => {
            appearance.set_color_scheme(v);
            true
        }
        (Some(FONT_SCALE_KEY), Some(v)) if matches!(v, "small" | "medium" | "large" | "xlarge") => {
            appearance.set_font_scale(v);
            true
        }
        _ => false,
    }
}

pub trait BrowserControlBootstrap: AppearanceTarget {
    fn init_appearance(&mut self);
    fn set_document_title(&mut self, title: &str);
    fn register_icon_resolver(&mut self);
    fn mount(&mut self);
}

pub fn bootstrap_browser_control(app: &mut impl BrowserControlBootstrap) {
    app.init_appearance();
    let i18n = crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n(Some(
        &crate::packages::app_i18n::src::createKimiI18n::detect(),
    ));
    app.set_document_title(&i18n.t("common.browserControlTitle", None));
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
        title: Option<String>,
        mounted: bool,
        icons: bool,
    }
    impl AppearanceTarget for App {
        fn set_color_scheme(&mut self, value: &str) { self.scheme = Some(value.into()); }
        fn set_font_scale(&mut self, value: &str) { self.scale = Some(value.into()); }
    }
    impl BrowserControlBootstrap for App {
        fn init_appearance(&mut self) {}
        fn set_document_title(&mut self, title: &str) { self.title = Some(title.into()); }
        fn register_icon_resolver(&mut self) { self.icons = true; }
        fn mount(&mut self) { self.mounted = true; }
    }

    #[core::prelude::v1::test]
    fn handles_storage_events_and_bootstraps() {
        let mut app = App::default();
        assert!(handle_storage_event(&mut app, Some(COLOR_SCHEME_KEY), Some("dark")));
        assert_eq!(app.scheme.as_deref(), Some("dark"));
        assert!(handle_storage_event(&mut app, Some(FONT_SCALE_KEY), Some("xlarge")));
        assert_eq!(app.scale.as_deref(), Some("xlarge"));
        assert!(!handle_storage_event(&mut app, Some(FONT_SCALE_KEY), Some("huge")));
        assert!(!handle_storage_event(&mut app, Some("other"), Some("dark")));
        bootstrap_browser_control(&mut app);
        assert_eq!(app.title.as_deref(), Some("Kimi Browser Control"));
        assert!(app.icons && app.mounted);
    }
}