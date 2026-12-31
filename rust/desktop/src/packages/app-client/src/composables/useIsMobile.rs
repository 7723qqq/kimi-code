//! Port of `packages/app-client/src/composables/useIsMobile.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useIsMobile.ts";
pub const TS_LINES: usize = 30;
pub const MOBILE_MAX_WIDTH: i64 = 640;

fn current_env(width: f64) -> bool {
    width <= MOBILE_MAX_WIDTH as f64
}

fn is_mobile_device_family(platform: &str) -> bool {
    matches!(platform.to_ascii_lowercase().as_str(), "ios" | "android")
}

pub fn use_is_wide_mobile(width: f64, platform: &str) -> bool {
    current_env(width) || is_mobile_device_family(platform)
}

pub fn mobile_query() -> String {
    format!("(max-width: {MOBILE_MAX_WIDTH}px)")
}

#[derive(Debug, Default)]
pub struct IsMobileState {
    pub value: bool,
}

impl IsMobileState {
    pub fn attach(&mut self, initial_matches: Option<bool>) {
        self.value = initial_matches.unwrap_or(false);
    }
    pub fn on_change(&mut self, matches: bool) {
        self.value = matches;
    }
}

pub fn use_is_mobile() -> IsMobileState {
    IsMobileState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn query_and_updates() {
        assert_eq!(mobile_query(), "(max-width: 640px)");
        let mut state = IsMobileState::default();
        assert!(!state.value);
        state.attach(Some(true));
        assert!(state.value);
        state.on_change(false);
        assert!(!state.value);
    }
}