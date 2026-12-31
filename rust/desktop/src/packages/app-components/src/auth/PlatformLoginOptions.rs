//! Port of `packages/app-components/src/auth/PlatformLoginOptions.vue` (393 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::oauth_login_cards::OPEN_PLATFORM_LOGIN_OPTIONS;
use crate::packages::app_i18n::src::i18n;

fn tr_en(key: &str) -> String {
    i18n::t(i18n::Locale::En, key).to_string()
}
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/auth/PlatformLoginOptions.vue";
pub const TS_LINES: usize = 393;

pub const TS_FUNCTIONS: &[&str] = &[
    "startGoogle",
    "cancelGoogle",
    "chooseApiPlatform",
    "backToList",
    "isHttpUrl",
    "selectedEffort",
    "validateApiKey",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const GOOGLE_POLL_INTERVAL_MS: u64 = 1500;
pub const MAX_GOOGLE_POLL_FAILURES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginOptionsMode {
    List,
    Google,
    ApiKey,
    ApiModels,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlatformLoginState {
    pub mode: LoginOptionsMode,
    pub platform_id: Option<String>,
    pub api_key: String,
    pub selected_model_id: String,
    pub thinking_enabled: bool,
    pub google_poll_failures: u32,
    pub google_error: String,
    pub api_error: String,
    pub busy: bool,
}

impl Default for LoginOptionsMode {
    fn default() -> Self {
        Self::List
    }
}

pub fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

pub fn platform_login_options_el(title: &str, options: &[String], error: &str, th: Theme) -> Div {
    let mut card = div()
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(title.to_string()));
    for opt in options {
        card = card.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(th.line)
                .bg(th.sunken)
                .px(px(10.))
                .py(px(8.))
                .text_size(px(12.))
                .text_color(th.text)
                .child(opt.clone()),
        );
    }
    if !error.is_empty() {
        card = card.child(div().text_size(px(11.)).text_color(th.danger).child(error.to_string()));
    }
    card
}

pub fn validate_api_key(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Err(tr_en("login.apiKeyRequired"))
    } else {
        Ok(trimmed.to_string())
    }
}

impl PlatformLoginState {
    pub fn start_google(&mut self) {
        self.mode = LoginOptionsMode::Google;
        self.google_poll_failures = 0;
        self.google_error.clear();
        self.busy = true;
    }

    pub fn cancel_google(&mut self) {
        self.mode = LoginOptionsMode::List;
        self.google_poll_failures = 0;
        self.google_error.clear();
        self.busy = false;
    }
}

pub fn selected_effort<'a>(
    thinking_enabled: bool,
    support_efforts: &'a [String],
    default_effort: Option<&'a str>,
) -> Option<&'a str> {
    if !thinking_enabled || support_efforts.is_empty() {
        return None;
    }
    default_effort.or_else(|| support_efforts.first().map(String::as_str))
}

impl PlatformLoginState {
    pub fn option_count() -> usize {
        OPEN_PLATFORM_LOGIN_OPTIONS.len()
    }

    pub fn choose_api_platform(&mut self, platform_id: impl Into<String>) {
        self.platform_id = Some(platform_id.into());
        self.api_key.clear();
        self.selected_model_id.clear();
        self.api_error.clear();
        self.mode = LoginOptionsMode::ApiKey;
    }

    pub fn back_to_list(&mut self) {
        self.api_error.clear();
        self.google_error.clear();
        self.mode = LoginOptionsMode::List;
    }

    pub fn on_google_poll_failure(&mut self, err: &str) -> bool {
        self.google_poll_failures += 1;
        if self.google_poll_failures >= MAX_GOOGLE_POLL_FAILURES {
            self.google_error = err.to_string();
            true
        } else {
            false
        }
    }

    pub fn on_google_poll_success(&mut self, status: &str) -> bool {
        self.google_poll_failures = 0;
        if status == "authenticated" {
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn manages_login_modes_poll_failures_and_effort_selection() {
        assert!(PlatformLoginState::option_count() >= 1);
        assert!(is_http_url("https://example.com"));
        assert!(!is_http_url("javascript:alert(1)"));
        assert_eq!(validate_api_key("  sk-123  "), Ok("sk-123".into()));
        assert!(validate_api_key("   ").is_err());

        let efforts = vec!["low".to_string(), "high".to_string()];
        assert_eq!(selected_effort(false, &efforts, Some("high")), None);
        assert_eq!(selected_effort(true, &efforts, Some("high")), Some("high"));
        assert_eq!(selected_effort(true, &efforts, None), Some("low"));

        let mut state = PlatformLoginState::default();
        assert!(!state.on_google_poll_failure("e1"));
        assert!(!state.on_google_poll_failure("e2"));
        assert!(state.on_google_poll_failure("e3"));
        assert_eq!(state.google_error, "e3");
        state.choose_api_platform("openai");
        assert_eq!(state.mode, LoginOptionsMode::ApiKey);
        state.back_to_list();
        assert_eq!(state.mode, LoginOptionsMode::List);
    }
}

pub fn error_message_of(error: &str) -> String {
    error.to_string()
}

pub fn stop_google_poll(timer_active: &mut bool) {
    *timer_active = false;
}

pub fn open_auth_url(url: &str) -> Option<String> {
    is_http_url(url).then(|| url.to_string())
}

pub fn reopen_auth_url(auth_url: Option<&str>) -> Option<String> {
    let url = auth_url?;
    open_auth_url(url)
}

pub fn poll_google_once(
    state: &mut PlatformLoginState,
    timer_active: &mut bool,
    result: Result<&str, &str>,
) -> bool {
    match result {
        Ok(status) => {
            let authed = state.on_google_poll_success(status);
            if authed || status == "failed" || status == "cancelled" {
                stop_google_poll(timer_active);
            }
            authed
        }
        Err(err) => {
            if state.on_google_poll_failure(err) {
                stop_google_poll(timer_active);
            }
            false
        }
    }
}

pub fn verify_api_key(key: &str, models_count: usize) -> Result<String, &'static str> {
    let cleaned = validate_api_key(key).map_err(|_| "api-key-required")?;
    if models_count == 0 {
        return Err("api-key-no-models");
    }
    Ok(cleaned)
}

pub fn apply_api_key(
    platform_id: &str,
    api_key: &str,
    model_id: &str,
    thinking: bool,
    efforts: &[String],
    default_effort: Option<&str>,
) -> Result<serde_json::Value, &'static str> {
    let key = validate_api_key(api_key).map_err(|_| "api-key-required")?;
    if platform_id.is_empty() || model_id.is_empty() {
        return Err("missing-platform-or-model");
    }
    let effort = selected_effort(thinking, efforts, default_effort);
    let mut payload = serde_json::json!({
        "platformId": platform_id,
        "apiKey": key,
        "modelId": model_id,
        "thinking": thinking,
    });
    if let Some(e) = effort {
        payload["effort"] = serde_json::Value::String(e.to_string());
    }
    Ok(payload)
}
