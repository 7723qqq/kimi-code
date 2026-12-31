//! Port of `packages/app-components/src/settings/PlanUpgradeCard.vue` (26 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::upgrade::open_upgrade;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/PlanUpgradeCard.vue";
pub const TS_LINES: usize = 26;

pub const TS_FUNCTIONS: &[&str] = &["upgradeActionLabelKey", "upgrade"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn upgrade_action_label_key() -> &'static str {
    "login.upgradeNow"
}

pub fn plan_upgrade_card_el(locale: Locale, th: Theme) -> Div {
    div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.accent_soft)
        .p(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text_strong).child(t(locale, "settings.planUsage.freeTitle").to_string()))
                .child(div().text_size(px(11.)).text_color(th.muted).child(t(locale, "settings.planUsage.freeHint").to_string())),
        )
        .child(
            div()
                .rounded(px(8.))
                .bg(th.accent)
                .px(px(10.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(th.text_strong)
                .child(t(locale, upgrade_action_label_key()).to_string()),
        )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanUpgradeCardState {
    pub locale: Locale,
    pub upgrade_clicks: u64,
}

impl Default for PlanUpgradeCardState {
    fn default() -> Self {
        Self { locale: Locale::En, upgrade_clicks: 0 }
    }
}

impl PlanUpgradeCardState {
    pub fn new(locale: Locale) -> Self {
        Self { locale, upgrade_clicks: 0 }
    }

    pub fn title(&self) -> String {
        t(self.locale, "settings.planUsage.title").to_string()
    }

    pub fn free_title(&self) -> String {
        t(self.locale, "settings.planUsage.freeTitle").to_string()
    }

    pub fn free_hint(&self) -> String {
        t(self.locale, "settings.planUsage.freeHint").to_string()
    }

    pub fn action_label(&self) -> String {
        t(self.locale, upgrade_action_label_key()).to_string()
    }

    pub fn upgrade(&mut self) {
        self.upgrade_clicks += 1;
        open_upgrade();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn exposes_upgrade_button_i18n_key() {
        assert_eq!(upgrade_action_label_key(), "login.upgradeNow");
        let state = PlanUpgradeCardState::new(Locale::Zh);
        assert_eq!(state.action_label(), t(Locale::Zh, "login.upgradeNow"));
        assert_eq!(state.title(), t(Locale::Zh, "settings.planUsage.title"));
        assert_eq!(state.free_title(), t(Locale::Zh, "settings.planUsage.freeTitle"));
        assert_eq!(state.free_hint(), t(Locale::Zh, "settings.planUsage.freeHint"));
    }

    #[core::prelude::v1::test]
    fn tracks_upgrade_clicks() {
        let mut state = PlanUpgradeCardState::new(Locale::En);
        state.upgrade();
        state.upgrade();
        assert_eq!(state.upgrade_clicks, 2);
    }
}
