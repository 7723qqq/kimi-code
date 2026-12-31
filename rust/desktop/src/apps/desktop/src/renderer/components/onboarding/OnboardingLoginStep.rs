//! Port of `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue` (364 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::lib::loginSource::with_desktop_login_source;
use crate::packages::app_core::src::lib::oauth_login_cards::{
    resolve_oauth_login_cards, OAuthLoginCard, OAuthLoginCardSpec, OAuthRegionSupport,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue";
pub const TS_LINES: usize = 364;
pub const COPIED_RESET_MS: u64 = 2_000;

pub const TS_FUNCTIONS: &[&str] = &[
    "startLogin",
    "backToChoice",
    "copyLink",
    "reopenVerification",
    "formatSeconds",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub signedIn: bool,
    pub onStartOAuthLogin: Value,
    pub onPollOAuthLogin: Value,
    pub flowId: String,
    pub status: String,
    pub resolvedAt: String,
    pub errorMessage: String,
    pub onCancelOAuthLogin: Value,
    pub onGetOAuthRegion: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginPhase {
    Choice,
    Flow,
}

pub fn format_seconds(seconds: i64) -> String {
    let clamped = seconds.max(0);
    let m = clamped / 60;
    let sec = clamped % 60;
    format!("{m}:{sec:02}")
}

pub fn verification_uri_complete(raw: &str, has_desktop_bridge: bool) -> String {
    if raw.is_empty() {
        return String::new();
    }
    if has_desktop_bridge {
        with_desktop_login_source(raw, true)
    } else {
        raw.to_string()
    }
}

pub fn default_login_cards(support: OAuthRegionSupport) -> Vec<OAuthLoginCard> {
    let region_cards = [
        OAuthLoginCardSpec {
            region: "mainland-cn".to_string(),
            title_key: "onboarding.login.kimiCnTitle".to_string(),
            hint_key: Some("onboarding.login.kimiCnHint".to_string()),
            domain: None,
        },
        OAuthLoginCardSpec {
            region: "global".to_string(),
            title_key: "onboarding.login.kimiOverseasTitle".to_string(),
            hint_key: Some("onboarding.login.kimiOverseasHint".to_string()),
            domain: None,
        },
    ];
    resolve_oauth_login_cards(
        support,
        &region_cards,
        "onboarding.login.kimiTitle",
        "onboarding.login.kimiHint",
    )
}

pub fn region_support_from_result(region: Option<&str>) -> OAuthRegionSupport {
    if region.is_some() {
        OAuthRegionSupport::Supported
    } else {
        OAuthRegionSupport::Unsupported
    }
}

pub fn can_reopen_verification(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Stateful controller mirroring `startLogin`, `backToChoice`, and `copyLink`
/// in `OnboardingLoginStep.vue`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingLoginState {
    pub phase: LoginPhase,
    pub region: Option<String>,
    pub copied: bool,
    pub error: Option<String>,
    pub verification_uri: String,
}

impl Default for LoginPhase {
    fn default() -> Self {
        Self::Choice
    }
}

impl OnboardingLoginState {
    pub fn reopen_verification(&self) -> bool {
        can_reopen_verification(&self.verification_uri)
    }

    pub fn on_platform_success(&mut self, region: Option<&str>) {
        self.start_login(region);
    }

    pub fn start_login(&mut self, region: Option<&str>) {
        self.region = region.map(str::to_string);
        self.phase = LoginPhase::Flow;
        self.error = None;
        self.copied = false;
    }

    pub fn back_to_choice(&mut self) {
        self.phase = LoginPhase::Choice;
        self.region = None;
        self.error = None;
        self.copied = false;
        self.verification_uri.clear();
    }

    pub fn copy_link(&mut self, copy: &mut dyn FnMut(&str) -> bool, has_desktop_bridge: bool) -> bool {
        let uri = verification_uri_complete(&self.verification_uri, has_desktop_bridge);
        if uri.is_empty() {
            return false;
        }
        let ok = copy(&uri);
        if ok {
            self.copied = true;
        }
        ok
    }
}

pub fn onboarding_login_step_el(props: &Props, phase: LoginPhase, support: OAuthRegionSupport) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let mut root = div().flex().flex_col().gap(px(12.0)).p(px(20.0));
    match phase {
        LoginPhase::Choice => {
            for card in default_login_cards(support) {
                root = root.child(
                    div()
                        .p(px(12.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(th.line)
                        .bg(th.bg)
                        .text_sm()
                        .text_color(th.text_strong)
                        .child(card.title_key),
                );
            }
        }
        LoginPhase::Flow => {
            root = root.child(
                div()
                    .text_sm()
                    .text_color(th.text)
                    .child(if props.status.is_empty() {
                        "Waiting for login…".to_string()
                    } else {
                        props.status.clone()
                    }),
            );
            if !props.errorMessage.is_empty() {
                root = root.child(div().text_xs().text_color(th.danger).child(props.errorMessage.clone()));
            }
        }
    }
    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_timers_and_resolves_region_cards_and_uris() {
        assert_eq!(format_seconds(0), "0:00");
        assert_eq!(format_seconds(65), "1:05");
        assert_eq!(format_seconds(600), "10:00");
        assert_eq!(format_seconds(-3), "0:00");
        assert_eq!(region_support_from_result(Some("global")), OAuthRegionSupport::Supported);
        assert_eq!(region_support_from_result(None), OAuthRegionSupport::Unsupported);
        assert_eq!(default_login_cards(OAuthRegionSupport::Supported).len(), 2);
        assert_eq!(default_login_cards(OAuthRegionSupport::Unsupported).len(), 1);
        assert_eq!(verification_uri_complete("", true), "");
        assert!(verification_uri_complete("https://auth.example.com/device", true).contains("https://auth.example.com/device"));
        assert!(can_reopen_verification("https://auth.example.com/device"));
        assert!(!can_reopen_verification("javascript:alert(1)"));
    }
}
