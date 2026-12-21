//! Port of packages/app-components/src/settings/fontPreviewChrome.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontPreviewChrome {
    Macos,
    Windows,
    Linux,
    Plain,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FontPreviewPlatform {
    pub is_macos_desktop: bool,
    pub is_windows_desktop: bool,
    pub is_linux_desktop: bool,
    pub has_custom_title_bar: bool,
}

pub fn font_preview_chrome(platform: FontPreviewPlatform) -> FontPreviewChrome {
    if platform.is_macos_desktop {
        return FontPreviewChrome::Macos;
    }
    if platform.is_windows_desktop {
        return FontPreviewChrome::Windows;
    }
    if platform.is_linux_desktop && platform.has_custom_title_bar {
        return FontPreviewChrome::Linux;
    }
    FontPreviewChrome::Plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn picks_chrome_with_platform_precedence() {
        let mac = FontPreviewPlatform {
            is_macos_desktop: true,
            is_windows_desktop: true,
            ..Default::default()
        };
        assert_eq!(font_preview_chrome(mac), FontPreviewChrome::Macos);
        let windows = FontPreviewPlatform {
            is_windows_desktop: true,
            ..Default::default()
        };
        assert_eq!(font_preview_chrome(windows), FontPreviewChrome::Windows);
        let linux = FontPreviewPlatform {
            is_linux_desktop: true,
            has_custom_title_bar: true,
            ..Default::default()
        };
        assert_eq!(font_preview_chrome(linux), FontPreviewChrome::Linux);
        let linux_plain = FontPreviewPlatform {
            is_linux_desktop: true,
            ..Default::default()
        };
        assert_eq!(font_preview_chrome(linux_plain), FontPreviewChrome::Plain);
        assert_eq!(font_preview_chrome(FontPreviewPlatform::default()), FontPreviewChrome::Plain);
    }
}