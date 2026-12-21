//! Port of `apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue` (364 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/onboarding/OnboardingLoginStep.vue";
pub const TS_LINES: usize = 364;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];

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
