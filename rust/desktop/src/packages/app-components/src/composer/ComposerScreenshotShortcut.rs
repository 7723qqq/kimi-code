//! Port of `packages/app-components/src/composer/ComposerScreenshotShortcut.vue` (61 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n;
use crate::prelude::*;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}

pub const TS_SOURCE: &str = "packages/app-components/src/composer/ComposerScreenshotShortcut.vue";
pub const TS_LINES: usize = 61;

pub const TS_FUNCTIONS: &[&str] = &["channelDisabled", "unavailableText", "tooltipText", "showsWarningStyle"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub keys: Vec<String>,
    pub unavailable: bool,
    pub failureReason: Option<String>,
}

pub fn channel_disabled(unavailable: bool, failure_reason: Option<&str>) -> bool {
    unavailable && failure_reason == Some("channel-disabled")
}

pub fn unavailable_text(unavailable: bool, failure_reason: Option<&str>) -> String {
    if channel_disabled(unavailable, failure_reason) {
        tr_en("shortcuts.channelDisabled")
    } else {
        tr_en("shortcuts.notGlobal")
    }
}

pub fn tooltip_text(unavailable: bool, failure_reason: Option<&str>) -> String {
    if unavailable {
        unavailable_text(unavailable, failure_reason)
    } else {
        tr_en("shortcuts.edit")
    }
}

pub fn shows_warning_style(unavailable: bool, failure_reason: Option<&str>) -> bool {
    unavailable && !channel_disabled(unavailable, failure_reason)
}

pub fn composer_screenshot_shortcut_el(
    keys: &[String],
    unavailable: bool,
    failure_reason: Option<&str>,
    th: Theme,
) -> Div {
    let warn = shows_warning_style(unavailable, failure_reason);
    div()
        .rounded(px(6.))
        .bg(if warn { th.warning_soft } else { th.hover })
        .px(px(6.))
        .py(px(2.))
        .text_size(px(11.))
        .text_color(if warn { th.warning } else { th.muted })
        .child(if unavailable {
            unavailable_text(unavailable, failure_reason)
        } else {
            keys.join("+")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn distinguishes_channel_disabled_from_unavailable_warning() {
        assert!(channel_disabled(true, Some("channel-disabled")));
        assert!(!shows_warning_style(true, Some("channel-disabled")));
        assert!(shows_warning_style(true, Some("conflicted")));
        assert!(!shows_warning_style(false, Some("conflicted")));
    }
}
