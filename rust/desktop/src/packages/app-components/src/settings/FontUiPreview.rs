//! Port of `packages/app-components/src/settings/FontUiPreview.vue` (643 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::settings::font_preview_chrome::{
    font_preview_chrome, FontPreviewChrome, FontPreviewPlatform,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/FontUiPreview.vue";
pub const TS_LINES: usize = 643;

pub const TS_FUNCTIONS: &[&str] = &["previewScale", "hasTitleBar"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const WINDOW_WIDTH: f64 = 900.0;
pub const WINDOW_HEIGHT: f64 = 440.0;
pub const MAX_HEIGHT: f64 = 380.0;
pub const MENU_KEYS: &[&str] = &[
    "app.menuFile",
    "app.menuEdit",
    "app.menuView",
    "app.menuHelp",
];

pub fn has_title_bar(chrome: &str) -> bool {
    chrome == "windows" || chrome == "linux"
}

pub fn font_ui_preview_el(chrome: &str, sample: &str, th: Theme) -> Div {
    let mut bar = div()
        .h(px(24.))
        .px(px(8.))
        .border_b(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(10.))
        .text_color(th.muted);
    if chrome == "mac" {
        bar = bar.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(div().w(px(8.)).h(px(8.)).rounded(px(4.)).bg(hsla(0.01, 0.75, 0.6, 1.0)))
                .child(div().w(px(8.)).h(px(8.)).rounded(px(4.)).bg(hsla(0.11, 0.8, 0.6, 1.0)))
                .child(div().w(px(8.)).h(px(8.)).rounded(px(4.)).bg(hsla(0.36, 0.6, 0.52, 1.0))),
        );
    } else if has_title_bar(chrome) {
        let mut menus = div().flex().flex_row().items_center().gap(px(8.));
        for key in MENU_KEYS {
            menus = menus.child(div().child(t(Locale::En, key)));
        }
        bar = bar
            .child(menus)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .text_color(th.faint)
                    .child("─")
                    .child("□")
                    .child("×"),
            );
    }
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .overflow_hidden()
        .flex()
        .flex_col()
        .when(chrome == "mac" || has_title_bar(chrome), |d| d.child(bar))
        .child(div().p(px(10.)).text_size(px(12.)).text_color(th.text).child(sample.to_string()))
}

pub fn preview_scale(frame_width: f64) -> f64 {
    let width = if frame_width > 0.0 { frame_width } else { WINDOW_WIDTH * 0.6 };
    (width / WINDOW_WIDTH).min(MAX_HEIGHT / WINDOW_HEIGHT)
}

pub trait FontUiPreviewHost {
    fn font_preview_platform(&self) -> FontPreviewPlatform;
}

#[derive(Default)]
pub struct DesktopFontUiPreviewHost {
    pub platform: FontPreviewPlatform,
}

impl FontUiPreviewHost for DesktopFontUiPreviewHost {
    fn font_preview_platform(&self) -> FontPreviewPlatform { self.platform.clone() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontUiPreviewState {
    pub props_chrome: Option<FontPreviewChrome>,
    pub chrome: FontPreviewChrome,
    pub title_bar: bool,
    pub locale: Locale,
    pub frame_width: f64,
    pub observer_active: bool,
    pub disposed: bool,
}

impl Default for FontUiPreviewState {
    fn default() -> Self {
        Self {
            props_chrome: None,
            chrome: FontPreviewChrome::Plain,
            title_bar: false,
            locale: Locale::En,
            frame_width: 0.0,
            observer_active: false,
            disposed: false,
        }
    }
}

impl FontUiPreviewState {
    pub fn new(chrome: Option<FontPreviewChrome>, locale: Locale) -> Self {
        Self {
            props_chrome: chrome,
            chrome: chrome.unwrap_or(FontPreviewChrome::Plain),
            title_bar: chrome
                .map(|chrome| has_title_bar(chrome_name(chrome)))
                .unwrap_or(false),
            locale,
            ..Self::default()
        }
    }

    pub fn sync(&mut self, host: &dyn FontUiPreviewHost) {
        self.chrome = self
            .props_chrome
            .unwrap_or_else(|| font_preview_chrome(host.font_preview_platform()));
        self.title_bar = has_title_bar(chrome_name(self.chrome));
    }

    pub fn sync_props(&mut self, host: &dyn FontUiPreviewHost, chrome: Option<FontPreviewChrome>) {
        self.props_chrome = chrome;
        self.sync(host);
    }

    pub fn on_mounted(&mut self, host: &dyn FontUiPreviewHost) {
        self.disposed = false;
        self.sync(host);
        self.observer_active = true;
    }

    pub fn on_frame_width(&mut self, width: f64) {
        self.frame_width = width.max(0.0);
    }

    pub fn scale(&self) -> f64 {
        preview_scale(self.frame_width)
    }

    pub fn menus(&self) -> Vec<String> {
        MENU_KEYS
            .iter()
            .map(|key| t(self.locale, key).to_string())
            .collect()
    }

    pub fn on_before_unmount(&mut self) {
        self.observer_active = false;
        self.disposed = true;
    }
}

fn chrome_name(chrome: FontPreviewChrome) -> &'static str {
    match chrome {
        FontPreviewChrome::Macos => "macos",
        FontPreviewChrome::Windows => "windows",
        FontPreviewChrome::Linux => "linux",
        FontPreviewChrome::Plain => "plain",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        platform: FontPreviewPlatform,
    }

    impl FontUiPreviewHost for Host {
        fn font_preview_platform(&self) -> FontPreviewPlatform {
            self.platform
        }
    }

    #[core::prelude::v1::test]
    fn computes_ui_preview_scale_and_title_bar_presence() {
        assert!(has_title_bar("windows"));
        assert!(has_title_bar("linux"));
        assert!(!has_title_bar("macos"));
        assert!((preview_scale(450.0) - 0.5).abs() < 1e-9);
        assert!((preview_scale(0.0) - 0.6).abs() < 1e-9);
    }

    #[core::prelude::v1::test]
    fn resolves_chrome_from_platform_and_updates_on_resize_and_props() {
        let host = Host {
            platform: FontPreviewPlatform {
                is_windows_desktop: true,
                ..Default::default()
            },
        };
        let mut state = FontUiPreviewState::default();
        state.on_mounted(&host);
        assert_eq!(state.chrome, FontPreviewChrome::Windows);
        assert!(state.title_bar);
        assert!(state.observer_active);
        state.on_frame_width(450.0);
        assert!((state.scale() - 0.5).abs() < 1e-9);
        assert_eq!(state.menus().len(), 4);
        assert_eq!(state.menus()[0], t(Locale::En, "app.menuFile"));

        state.sync_props(&host, Some(FontPreviewChrome::Macos));
        assert_eq!(state.chrome, FontPreviewChrome::Macos);
        assert!(!state.title_bar);
        state.sync_props(&host, None);
        assert_eq!(state.chrome, FontPreviewChrome::Windows);
        state.on_before_unmount();
        assert!(state.disposed && !state.observer_active);
    }
}
