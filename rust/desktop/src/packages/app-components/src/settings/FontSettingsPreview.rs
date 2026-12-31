//! Port of `packages/app-components/src/settings/FontSettingsPreview.vue` (198 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::composables::use_font_prefs::FontTarget;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/FontSettingsPreview.vue";
pub const TS_LINES: usize = 198;

pub const TS_FUNCTIONS: &[&str] = &["codeLineNumbers"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const CODE_KEYWORDS: &[&str] = &["float", "const", "auto", "return"];

pub fn font_settings_preview_el(sample: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .p(px(10.))
        .text_size(px(12.))
        .text_color(th.text)
        .child(sample.to_string())
}

pub const INVERSE_SQUARE_ROOT: &str = "float Q_rsqrt(float number) {
  const float x2 = number * 0.5f;
  // evil floating point bit level hacking
  auto i = std::bit_cast<std::uint32_t>(number);
  i = 0x5f3759df - (i >> 1);        // what the heck?
  float y = std::bit_cast<float>(i);
  y = y * (1.5f - (x2 * y * y));    // 1st iteration
//y = y * (1.5f - (x2 * y * y));    // 2nd iteration, unnecessary
  return y;
}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontPreviewLandingLine {
    pub role: &'static str,
    pub time: &'static str,
    pub key: &'static str,
}

pub const LANDING_LINES: &[FontPreviewLandingLine] = &[
    FontPreviewLandingLine {
        role: "user",
        time: "1969-07-20T20:14:08Z",
        key: "settings.fontPreviewApolloGo",
    },
    FontPreviewLandingLine {
        role: "assistant",
        time: "1969-07-20T20:17:58Z",
        key: "settings.fontPreviewApolloLanded",
    },
    FontPreviewLandingLine {
        role: "user",
        time: "1969-07-20T20:18:06Z",
        key: "settings.fontPreviewApolloCopy",
    },
    FontPreviewLandingLine {
        role: "assistant",
        time: "1969-07-20T20:27:16Z",
        key: "settings.fontPreviewApolloCrater",
    },
];

pub fn code_line_numbers(source: &str) -> Vec<usize> {
    (1..=source.split('\n').count()).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontSettingsPreviewState {
    pub target: FontTarget,
    pub chrome: Option<String>,
    pub locale: Locale,
}

impl FontSettingsPreviewState {
    pub fn new(target: FontTarget, chrome: Option<&str>, locale: Locale) -> Self {
        Self {
            target,
            chrome: chrome.map(str::to_string),
            locale,
        }
    }

    pub fn code_lines(&self) -> Vec<usize> {
        code_line_numbers(INVERSE_SQUARE_ROOT)
    }

    pub fn landing(&self) -> Vec<(&'static str, &'static str, String)> {
        LANDING_LINES
            .iter()
            .map(|line| (line.role, line.time, t(self.locale, line.key).to_string()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn numbers_each_preview_code_line() {
        assert_eq!(code_line_numbers("a\nb\nc"), vec![1, 2, 3]);
        let state = FontSettingsPreviewState::new(FontTarget::Ui, Some("macos"), Locale::En);
        assert_eq!(state.code_lines().len(), INVERSE_SQUARE_ROOT.split('\n').count());
        let landing = state.landing();
        assert_eq!(landing.len(), 4);
        assert_eq!(landing[0].0, "user");
        assert_eq!(
            landing[1].2,
            t(Locale::En, "settings.fontPreviewApolloLanded")
        );
        assert_eq!(CODE_KEYWORDS.len(), 4);
        assert_eq!(state.chrome.as_deref(), Some("macos"));
    }
}
