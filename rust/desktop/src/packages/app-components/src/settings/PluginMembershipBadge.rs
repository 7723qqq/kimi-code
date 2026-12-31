//! Port of `packages/app-components/src/extensions/plugins/PluginMembershipBadge.vue` (30 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginMembershipBadge.vue";
pub const TS_LINES: usize = 30;

pub const TS_FUNCTIONS: &[&str] = &["badgeLabelKey", "badgeLabel", "badgeTooltip"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn badge_label_key() -> &'static str {
    "settings.plugins.membership"
}

pub fn plugin_membership_badge_el(locale: Locale, th: Theme) -> Div {
    div()
        .rounded(px(6.))
        .bg(th.accent_soft)
        .px(px(6.))
        .py(px(1.))
        .text_size(px(11.))
        .text_color(th.accent)
        .child(t(locale, badge_label_key()).to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginMembershipBadgeState {
    pub locale: Locale,
}

impl Default for PluginMembershipBadgeState {
    fn default() -> Self {
        Self { locale: Locale::En }
    }
}

impl PluginMembershipBadgeState {
    pub fn new(locale: Locale) -> Self {
        Self { locale }
    }

    pub fn label(&self) -> String {
        t(self.locale, badge_label_key()).to_string()
    }

    pub fn tooltip(&self) -> String {
        t(self.locale, "settings.plugins.membershipTooltip").to_string()
    }

    pub fn badge_tooltip(&self) -> String {
        self.tooltip()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_membership_badge_key() {
        assert_eq!(badge_label_key(), "settings.plugins.membership");
        let state = PluginMembershipBadgeState::new(Locale::En);
        assert_eq!(state.label(), t(Locale::En, "settings.plugins.membership"));
        assert_eq!(
            state.tooltip(),
            t(Locale::En, "settings.plugins.membershipTooltip")
        );
        let zh = PluginMembershipBadgeState::new(Locale::Zh);
        assert_eq!(zh.label(), t(Locale::Zh, "settings.plugins.membership"));
        assert_eq!(
            zh.tooltip(),
            t(Locale::Zh, "settings.plugins.membershipTooltip")
        );
    }
}
