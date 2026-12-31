//! Port of `apps/desktop/src/renderer/composables/useQuotaResetCards.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::{
    QuotaResetCard, QuotaResetCardActionOptions, QuotaResetCardEligibilityResult,
    QuotaResetCardUseResult, QuotaResetCardsQuery, QuotaResetCardsResult,
};
use crate::packages::app_core::src::lib::plan_usage::{
    isQuotaResetBusinessErrorCode, quotaResetApiLanguage,
};
use serde_json::{json, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useQuotaResetCards.ts";
pub const TS_LINES: usize = 390;

pub const TS_FUNCTIONS: &[&str] = &["useQuotaResetCards"];

pub const DEFAULT_HISTORY_PAGE_SIZE: i64 = 20;

pub trait QuotaResetCardsApi {
    fn has_list_quota_reset_cards(&self) -> bool {
        true
    }
    fn has_get_quota_reset_card_eligibility(&self) -> bool {
        true
    }
    fn has_use_quota_reset_card(&self) -> bool {
        true
    }
    fn list_quota_reset_cards(&mut self, query: &QuotaResetCardsQuery) -> QuotaResetCardsResult;
    fn get_quota_reset_card_eligibility(
        &mut self,
        card_id: &str,
        options: &QuotaResetCardActionOptions,
    ) -> QuotaResetCardEligibilityResult;
    fn use_quota_reset_card(
        &mut self,
        card_id: &str,
        options: &QuotaResetCardActionOptions,
    ) -> QuotaResetCardUseResult;
}

#[derive(Default)]
pub struct DesktopQuotaResetCardsApi {
    pub http: Option<crate::packages::app_core::src::api::daemon::http::Http>,
    pub cancellation: crate::packages::app_core::src::api::daemon::http::HttpCancellation,
    pub expected_user_id: Option<String>,
}

type QuotaRequestError = (String, Option<f64>, Option<String>);

impl DesktopQuotaResetCardsApi {
    fn invalid_response() -> QuotaRequestError {
        ("Invalid quota reset card daemon response".to_string(), None, None)
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, QuotaRequestError> {
        self.cancellation.check().map_err(|error| (error, None, None))?;
        let http = match &self.http {
            Some(http) => http.clone(),
            None => crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().map_err(|error| (error.message(), None, None))?,
        };
        if let Some(expected) = &self.expected_user_id {
            let info = http.request_detailed_cancellable("GET", "/api/v1/oauth/userinfo", None, &self.cancellation)
                .map_err(|(code, message, _)| (message, None, (code != 0).then(|| code.to_string())))?;
            if info["kind"] != "ok" || info["userInfo"]["userId"].as_str() != Some(expected.as_str()) {
                self.cancellation.cancel();
                return Err(("Quota reset card account changed".to_string(), None, None));
            }
        }
        let value = http.request_detailed_cancellable(method, path, body, &self.cancellation)
            .map_err(|(code, message, _)| (message, None, (code != 0).then(|| code.to_string())))?;
        self.cancellation.check().map_err(|error| (error, None, None))?;
        match value["kind"].as_str() {
            Some("ok") => Ok(value),
            Some("error") => Err((value["message"].as_str().ok_or_else(Self::invalid_response)?.to_string(), value["status"].as_f64(), value["error_code"].as_str().map(str::to_string))),
            _ => Err(Self::invalid_response()),
        }
    }

    fn card(value: &Value) -> Result<QuotaResetCard, QuotaRequestError> {
        let text = |key| value.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(Self::invalid_response);
        let used_at = match value.get("used_at") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) => Some(value.clone()),
            _ => return Err(Self::invalid_response()),
        };
        Ok(QuotaResetCard { id: text("id")?, cardName: text("card_name")?, status: text("status")?, expiredAt: text("expired_at")?, usedAt: used_at })
    }

    fn query_path(path: &str, values: &[(&str, Option<String>)]) -> String {
        let query = values.iter().filter_map(|(key, value)| value.as_ref().map(|value| format!("{key}={}", crate::pathEncoding::url_escape_segment(value)))).collect::<Vec<_>>().join("&");
        if query.is_empty() { path.to_string() } else { format!("{path}?{query}") }
    }
}

impl QuotaResetCardsApi for DesktopQuotaResetCardsApi {
    fn list_quota_reset_cards(&mut self, query: &QuotaResetCardsQuery) -> QuotaResetCardsResult {
        let path = Self::query_path("/api/v1/oauth/quota-reset-cards", &[("page_size", query.pageSize.map(|size| size.to_string())), ("page_token", query.pageToken.clone()), ("language", query.language.clone())]);
        let result = self.request("GET", &path, None).and_then(|value| {
            let cards = |key| value.get(key).and_then(Value::as_array).ok_or_else(Self::invalid_response)?.iter().map(Self::card).collect::<Result<Vec<_>, _>>();
            let next = match value.get("next_page_token") { None | Some(Value::Null) => None, Some(Value::String(token)) => Some(token.clone()), _ => return Err(Self::invalid_response()) };
            Ok(QuotaResetCardsResult::Ok { availableCards: cards("available_cards")?, historyCards: cards("history_cards")?, nextPageToken: next })
        });
        result.unwrap_or_else(|(message, status, errorCode)| QuotaResetCardsResult::Error { message, status, errorCode })
    }

    fn get_quota_reset_card_eligibility(&mut self, card_id: &str, options: &QuotaResetCardActionOptions) -> QuotaResetCardEligibilityResult {
        let path = Self::query_path(&format!("/api/v1/oauth/quota-reset-cards/{}/eligibility", crate::pathEncoding::url_escape_segment(card_id)), &[("language", options.language.clone())]);
        let result = self.request("GET", &path, None).and_then(|value| {
            let flag = |key| value.get(key).and_then(Value::as_bool).ok_or_else(Self::invalid_response);
            Ok(QuotaResetCardEligibilityResult::Ok { usable: flag("usable")?, reason: value["reason"].as_str().ok_or_else(Self::invalid_response)?.to_string(), isLegacyPlan: flag("is_legacy_plan")?, resetCode5h: flag("reset_code_5h")?, resetCode7d: flag("reset_code_7d")? })
        });
        result.unwrap_or_else(|(message, status, errorCode)| QuotaResetCardEligibilityResult::Error { message, status, errorCode })
    }

    fn use_quota_reset_card(&mut self, card_id: &str, options: &QuotaResetCardActionOptions) -> QuotaResetCardUseResult {
        let path = format!("/api/v1/oauth/quota-reset-cards/{}/use", crate::pathEncoding::url_escape_segment(card_id));
        let mut body = json!({});
        if let Some(language) = &options.language { body["language"] = json!(language); }
        let result = self.request("POST", &path, Some(body)).and_then(|value| {
            Ok(QuotaResetCardUseResult::Ok { card: Self::card(&value["card"])?, quotaRefreshed: value["quota_refreshed"].as_bool().ok_or_else(Self::invalid_response)? })
        });
        result.unwrap_or_else(|(message, status, errorCode)| QuotaResetCardUseResult::Error { message, status, errorCode })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaToast {
    pub layout: &'static str,
    pub mode: &'static str,
    pub variant: &'static str,
    pub title: String,
}

pub trait QuotaResetCardsHost {
    fn t(&mut self, key: &str) -> String;
    fn toast(&mut self, toast: &QuotaToast);
    fn on_quota_changed(&mut self) {}
}

pub struct DesktopQuotaResetCardsHost {
    pub locale: crate::packages::app_i18n::src::i18n::Locale,
    pub toasts: Vec<QuotaToast>,
    pub quota_changed: u64,
}

impl Default for DesktopQuotaResetCardsHost {
    fn default() -> Self {
        Self { locale: crate::packages::app_i18n::src::i18n::Locale::En, toasts: Vec::new(), quota_changed: 0 }
    }
}

impl QuotaResetCardsHost for DesktopQuotaResetCardsHost {
    fn t(&mut self, key: &str) -> String {
        crate::packages::app_i18n::src::i18n::t(self.locale, key).to_string()
    }
    fn toast(&mut self, toast: &QuotaToast) {
        self.toasts.push(toast.clone());
    }
    fn on_quota_changed(&mut self) {
        self.quota_changed += 1;
    }
}

#[derive(Clone, Debug)]
pub struct QuotaResetCardsController {
    loading: bool,
    loaded: bool,
    load_error: Option<String>,
    available_cards: Vec<QuotaResetCard>,
    history_cards: Vec<QuotaResetCard>,
    next_page_token: Option<String>,
    loading_more_history: bool,
    eligibility_unsupported: bool,
    checking_card_id: Option<String>,
    confirm_card: Option<QuotaResetCard>,
    submitting_use: bool,
    no_quota_card: Option<QuotaResetCard>,
    load_generation: u64,
}

impl Default for QuotaResetCardsController {
    fn default() -> Self {
        Self::new()
    }
}

impl QuotaResetCardsController {
    pub fn new() -> Self {
        Self {
            loading: false,
            loaded: false,
            load_error: None,
            available_cards: Vec::new(),
            history_cards: Vec::new(),
            next_page_token: None,
            loading_more_history: false,
            eligibility_unsupported: false,
            checking_card_id: None,
            confirm_card: None,
            submitting_use: false,
            no_quota_card: None,
            load_generation: 0,
        }
    }

    pub fn loading(&self) -> bool {
        self.loading
    }
    pub fn loaded(&self) -> bool {
        self.loaded
    }
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }
    pub fn available_cards(&self) -> &[QuotaResetCard] {
        &self.available_cards
    }
    pub fn history_cards(&self) -> &[QuotaResetCard] {
        &self.history_cards
    }
    pub fn next_page_token(&self) -> Option<&str> {
        self.next_page_token.as_deref()
    }
    pub fn loading_more_history(&self) -> bool {
        self.loading_more_history
    }
    pub fn eligibility_unsupported(&self) -> bool {
        self.eligibility_unsupported
    }
    pub fn checking_card_id(&self) -> Option<&str> {
        self.checking_card_id.as_deref()
    }
    pub fn confirm_card(&self) -> Option<&QuotaResetCard> {
        self.confirm_card.as_ref()
    }
    pub fn submitting_use(&self) -> bool {
        self.submitting_use
    }
    pub fn no_quota_card(&self) -> Option<&QuotaResetCard> {
        self.no_quota_card.as_ref()
    }

    fn toast(host: &mut dyn QuotaResetCardsHost, variant: &'static str, title: String) {
        host.toast(&QuotaToast { layout: "bar", mode: "replace", variant, title });
    }

    fn clear_state(&mut self) {
        self.load_generation += 1;
        self.loading = false;
        self.loaded = false;
        self.load_error = None;
        self.available_cards.clear();
        self.history_cards.clear();
        self.next_page_token = None;
        self.loading_more_history = false;
        self.eligibility_unsupported = false;
        self.checking_card_id = None;
        self.confirm_card = None;
        self.submitting_use = false;
        self.no_quota_card = None;
    }

    fn prefetch_plan_support(
        &mut self,
        first_card_id: &str,
        generation: u64,
        locale: &str,
        api: &mut dyn QuotaResetCardsApi,
    ) {
        self.prefetch_plan_support_with_locale(first_card_id, generation, locale, api);
    }

    fn prefetch_plan_support_with_locale(
        &mut self,
        first_card_id: &str,
        generation: u64,
        locale: &str,
        api: &mut dyn QuotaResetCardsApi,
    ) {
        if !api.has_get_quota_reset_card_eligibility() {
            return;
        }
        let res = api.get_quota_reset_card_eligibility(
            first_card_id,
            &QuotaResetCardActionOptions { language: Some(quotaResetApiLanguage(locale)) },
        );
        if generation != self.load_generation {
            return;
        }
        match res {
            QuotaResetCardEligibilityResult::Ok { usable, reason, .. } => {
                self.eligibility_unsupported = !usable && reason == "not_paid_member";
            }
            QuotaResetCardEligibilityResult::Error { errorCode, .. } => {
                if errorCode.as_deref() == Some("REASON_QUOTA_RESET_NOT_PAID_MEMBER") {
                    self.eligibility_unsupported = true;
                }
            }
        }
    }

    pub fn load(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        locale: &str,
        silent: bool,
    ) -> bool {
        if !signed_in {
            self.clear_state();
            return false;
        }
        if !api.has_list_quota_reset_cards() {
            return false;
        }
        self.load_generation += 1;
        let generation = self.load_generation;
        let silent = silent && self.loaded;
        if !silent {
            self.loading = true;
            self.load_error = None;
        }
        let res = api.list_quota_reset_cards(&QuotaResetCardsQuery {
            pageSize: Some(DEFAULT_HISTORY_PAGE_SIZE),
            pageToken: None,
            language: Some(quotaResetApiLanguage(locale)),
        });
        let mut loaded_ok = false;
        if generation == self.load_generation {
            match res {
                QuotaResetCardsResult::Error { message, .. } => {
                    if !silent {
                        self.load_error = Some(if message.is_empty() {
                            host.t("settings.quotaReset.loadFailed")
                        } else {
                            message
                        });
                    }
                }
                QuotaResetCardsResult::Ok { availableCards, historyCards, nextPageToken } => {
                    self.available_cards = availableCards;
                    self.history_cards = historyCards;
                    self.next_page_token = nextPageToken;
                    self.load_error = None;
                    self.loaded = true;
                    loaded_ok = true;
                    if let Some(first) = self.available_cards.first().cloned() {
                        self.prefetch_plan_support_with_locale(&first.id, generation, locale, api);
                    } else {
                        self.eligibility_unsupported = false;
                    }
                }
            }
        }
        if generation == self.load_generation && !silent {
            self.loading = false;
        }
        loaded_ok
    }

    pub fn reload(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        locale: &str,
    ) -> bool {
        self.load(api, host, signed_in, locale, false)
    }

    pub fn load_more_history(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        locale: &str,
    ) {
        let Some(token) = self.next_page_token.clone().filter(|token| !token.is_empty()) else {
            return;
        };
        if self.loading_more_history || !signed_in || !api.has_list_quota_reset_cards() {
            return;
        }
        let generation = self.load_generation;
        self.loading_more_history = true;
        let res = api.list_quota_reset_cards(&QuotaResetCardsQuery {
            pageSize: Some(DEFAULT_HISTORY_PAGE_SIZE),
            pageToken: Some(token),
            language: Some(quotaResetApiLanguage(locale)),
        });
        if generation != self.load_generation {
            return;
        }
        match res {
            QuotaResetCardsResult::Error { message, errorCode, .. } => {
                let title = if isQuotaResetBusinessErrorCode(errorCode.as_deref()) && !message.is_empty() {
                    message
                } else {
                    host.t("settings.quotaReset.loadFailed")
                };
                Self::toast(host, "danger", title);
            }
            QuotaResetCardsResult::Ok { availableCards, historyCards, nextPageToken } => {
                self.available_cards = availableCards;
                let mut existing: std::collections::HashSet<String> = self.history_cards.iter().map(|item| item.id.clone()).collect();
                for item in historyCards {
                    if existing.insert(item.id.clone()) { self.history_cards.push(item); }
                }
                self.next_page_token = nextPageToken;
            }
        }
        if generation == self.load_generation {
            self.loading_more_history = false;
        }
    }

    pub fn request_use_card(
        &mut self,
        card: &QuotaResetCard,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        locale: &str,
    ) {
        if self.checking_card_id.is_some()
            || self.submitting_use
            || !signed_in
            || !api.has_get_quota_reset_card_eligibility()
        {
            return;
        }
        let generation = self.load_generation;
        self.checking_card_id = Some(card.id.clone());
        let res = api.get_quota_reset_card_eligibility(
            &card.id,
            &QuotaResetCardActionOptions { language: Some(quotaResetApiLanguage(locale)) },
        );
        if generation == self.load_generation {
            match res {
                QuotaResetCardEligibilityResult::Error { message, errorCode, .. } => {
                    if errorCode.as_deref() == Some("REASON_QUOTA_RESET_NOT_PAID_MEMBER") {
                        self.eligibility_unsupported = true;
                    } else {
                        let title = if isQuotaResetBusinessErrorCode(errorCode.as_deref()) && !message.is_empty() {
                            message
                        } else {
                            host.t("settings.quotaReset.toastUnavailable")
                        };
                        Self::toast(host, "danger", title);
                        if matches!(
                            errorCode.as_deref(),
                            Some("REASON_QUOTA_RESET_CARD_EXPIRED")
                                | Some("REASON_QUOTA_RESET_CARD_USED")
                                | Some("REASON_QUOTA_RESET_CARD_NOT_FOUND")
                        ) {
                            self.load(api, host, signed_in, locale, true);
                        }
                    }
                }
                QuotaResetCardEligibilityResult::Ok { usable, reason, .. } => {
                    if usable {
                        self.eligibility_unsupported = false;
                        self.confirm_card = Some(card.clone());
                    } else if reason == "no_quota_used" {
                        self.no_quota_card = Some(card.clone());
                    } else if reason == "not_paid_member" {
                        self.eligibility_unsupported = true;
                    } else {
                        let title = host.t("settings.quotaReset.toastUnavailable");
                        Self::toast(host, "danger", title);
                        if reason == "card_expired" || reason == "card_used" {
                            self.load(api, host, signed_in, locale, true);
                        }
                    }
                }
            }
        }
        if self.checking_card_id.as_deref() == Some(card.id.as_str()) {
            self.checking_card_id = None;
        }
    }

    pub fn confirm_use_card(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        locale: &str,
    ) {
        let Some(card) = self.confirm_card.clone() else { return };
        if self.submitting_use || !signed_in || !api.has_use_quota_reset_card() {
            return;
        }
        let generation = self.load_generation;
        self.submitting_use = true;
        let res = api.use_quota_reset_card(
            &card.id,
            &QuotaResetCardActionOptions { language: Some(quotaResetApiLanguage(locale)) },
        );
        if generation != self.load_generation {
            return;
        }
        match res {
            QuotaResetCardUseResult::Error { message, errorCode, .. } => {
                self.submitting_use = false;
                let title = if isQuotaResetBusinessErrorCode(errorCode.as_deref()) && !message.is_empty() {
                    message
                } else {
                    host.t("settings.quotaReset.toastFailed")
                };
                Self::toast(host, "danger", title);
            }
            QuotaResetCardUseResult::Ok { card: updated, quotaRefreshed } => {
                self.submitting_use = false;
                self.confirm_card = None;
                if !quotaRefreshed && updated.status == "used" {
                    self.available_cards.retain(|item| item.id != card.id);
                    let mut history = vec![updated.clone()];
                    history.extend(self.history_cards.iter().filter(|item| item.id != updated.id).cloned());
                    self.history_cards = history;
                }
                let key = if quotaRefreshed {
                    "settings.quotaReset.toastQuotaRefreshed"
                } else {
                    "settings.quotaReset.toastSuccess"
                };
                let title = host.t(key);
                Self::toast(host, "success", title);
                self.load(api, host, signed_in, locale, true);
                host.on_quota_changed();
            }
        }
    }

    pub fn dismiss_confirm(&mut self) {
        if self.submitting_use {
            return;
        }
        self.confirm_card = None;
    }

    pub fn dismiss_no_quota(&mut self) {
        self.no_quota_card = None;
    }

    pub fn sync_visibility(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        active: bool,
        locale: &str,
    ) {
        if !signed_in {
            self.clear_state();
            return;
        }
        if active && !self.loaded && !self.loading {
            self.load(api, host, signed_in, locale, false);
        }
    }

    pub fn on_language_change(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        active: bool,
        locale: &str,
    ) {
        if !signed_in {
            return;
        }
        if active || self.loaded {
            self.load(api, host, signed_in, locale, true);
        }
    }

    pub fn on_account_key_change(
        &mut self,
        api: &mut dyn QuotaResetCardsApi,
        host: &mut dyn QuotaResetCardsHost,
        signed_in: bool,
        active: bool,
        locale: &str,
    ) {
        if !signed_in {
            return;
        }
        self.loaded = false;
        if active {
            self.load(api, host, signed_in, locale, false);
        }
    }
}

pub fn use_quota_reset_cards() -> QuotaResetCardsController {
    QuotaResetCardsController::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, status: &str) -> QuotaResetCard {
        QuotaResetCard {
            id: id.into(),
            cardName: format!("额度重置卡 · {id}"),
            status: status.into(),
            expiredAt: "2026-12-20T15:59:00.000Z".into(),
            usedAt: None,
        }
    }

    #[derive(Default)]
    struct Host {
        toasts: Vec<QuotaToast>,
        quota_changed: usize,
    }

    impl QuotaResetCardsHost for Host {
        fn t(&mut self, key: &str) -> String {
            key.to_string()
        }
        fn toast(&mut self, toast: &QuotaToast) {
            self.toasts.push(toast.clone());
        }
        fn on_quota_changed(&mut self) {
            self.quota_changed += 1;
        }
    }

    struct Api {
        list_results: Vec<QuotaResetCardsResult>,
        eligibility: Vec<QuotaResetCardEligibilityResult>,
        use_result: Option<QuotaResetCardUseResult>,
        list_queries: Vec<QuotaResetCardsQuery>,
        eligibility_calls: Vec<String>,
        use_calls: Vec<(String, Option<String>)>,
    }

    impl Default for Api {
        fn default() -> Self {
            Self {
                list_results: Vec::new(),
                eligibility: Vec::new(),
                use_result: None,
                list_queries: Vec::new(),
                eligibility_calls: Vec::new(),
                use_calls: Vec::new(),
            }
        }
    }

    impl QuotaResetCardsApi for Api {
        fn list_quota_reset_cards(&mut self, query: &QuotaResetCardsQuery) -> QuotaResetCardsResult {
            self.list_queries.push(query.clone());
            if self.list_results.is_empty() {
                QuotaResetCardsResult::Ok {
                    availableCards: Vec::new(),
                    historyCards: Vec::new(),
                    nextPageToken: None,
                }
            } else {
                self.list_results.remove(0)
            }
        }
        fn get_quota_reset_card_eligibility(
            &mut self,
            card_id: &str,
            _options: &QuotaResetCardActionOptions,
        ) -> QuotaResetCardEligibilityResult {
            self.eligibility_calls.push(card_id.to_string());
            if self.eligibility.is_empty() {
                QuotaResetCardEligibilityResult::Ok {
                    usable: true,
                    reason: "none".into(),
                    isLegacyPlan: true,
                    resetCode5h: true,
                    resetCode7d: true,
                }
            } else {
                self.eligibility.remove(0)
            }
        }
        fn use_quota_reset_card(
            &mut self,
            card_id: &str,
            options: &QuotaResetCardActionOptions,
        ) -> QuotaResetCardUseResult {
            self.use_calls.push((card_id.to_string(), options.language.clone()));
            self.use_result.take().unwrap_or(QuotaResetCardUseResult::Error {
                message: "missing".into(),
                status: None,
                errorCode: None,
            })
        }
    }

    #[core::prelude::v1::test]
    fn loads_cards_with_language_and_prefetches_eligibility() {
        let mut controller = QuotaResetCardsController::new();
        let mut host = Host::default();
        let mut api = Api::default();
        api.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("card-25-a", "available"), card("card-50-b", "available")],
            historyCards: vec![card("hist", "used")],
            nextPageToken: Some("page_2".into()),
        });
        controller.sync_visibility(&mut api, &mut host, true, true, "zh-CN");
        assert!(controller.loaded());
        assert_eq!(controller.available_cards().len(), 2);
        assert_eq!(controller.history_cards().len(), 1);
        assert_eq!(controller.next_page_token(), Some("page_2"));
        assert_eq!(api.list_queries[0].pageSize, Some(20));
        assert_eq!(api.list_queries[0].language.as_deref(), Some("zh-CN"));
        assert_eq!(api.eligibility_calls, vec!["card-25-a"]);
        assert!(!controller.eligibility_unsupported());

        let mut unsupported = Api::default();
        unsupported.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("card-25-a", "available")],
            historyCards: vec![],
            nextPageToken: None,
        });
        unsupported.eligibility.push(QuotaResetCardEligibilityResult::Ok {
            usable: false,
            reason: "not_paid_member".into(),
            isLegacyPlan: true,
            resetCode5h: true,
            resetCode7d: false,
        });
        let mut controller2 = QuotaResetCardsController::new();
        controller2.load(&mut unsupported, &mut host, true, "en-US", false);
        assert!(controller2.eligibility_unsupported());
        assert_eq!(unsupported.list_queries[0].language.as_deref(), Some("en-US"));
    }

    #[core::prelude::v1::test]
    fn surfaces_load_error_and_clears_when_signed_out() {
        let mut controller = QuotaResetCardsController::new();
        let mut host = Host::default();
        let mut api = Api::default();
        api.list_results.push(QuotaResetCardsResult::Error { message: String::new(), status: None, errorCode: None });
        controller.load(&mut api, &mut host, true, "zh", false);
        assert_eq!(controller.load_error(), Some("settings.quotaReset.loadFailed"));
        assert!(!controller.loading());
        controller.load(&mut api, &mut host, false, "zh", false);
        assert!(!controller.loaded());
        assert_eq!(controller.load_error(), None);
    }

    #[core::prelude::v1::test]
    fn loads_more_history_dedupes_and_reports_business_error() {
        let mut controller = QuotaResetCardsController::new();
        let mut host = Host::default();
        let mut api = Api::default();
        api.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("a", "available")],
            historyCards: vec![card("used", "used")],
            nextPageToken: Some("page_2".into()),
        });
        controller.load(&mut api, &mut host, true, "zh-CN", false);
        api.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("a", "available")],
            historyCards: vec![card("used", "used"), card("expired", "expired")],
            nextPageToken: None,
        });
        controller.load_more_history(&mut api, &mut host, true, "zh-CN");
        assert_eq!(controller.history_cards().len(), 2);
        assert_eq!(controller.next_page_token(), None);
        assert_eq!(api.list_queries[1].pageToken.as_deref(), Some("page_2"));
        assert!(!controller.loading_more_history());

        api.list_results.push(QuotaResetCardsResult::Error {
            message: "Business failure".into(),
            status: None,
            errorCode: Some("REASON_QUOTA_RESET_CARD_USED".into()),
        });
        controller.next_page_token = Some("page_3".into());
        controller.load_more_history(&mut api, &mut host, true, "zh-CN");
        assert_eq!(host.toasts.last().unwrap().title, "Business failure");
        assert_eq!(host.toasts.last().unwrap().variant, "danger");
    }

    #[core::prelude::v1::test]
    fn requests_eligibility_and_confirms_card_use() {
        let mut controller = QuotaResetCardsController::new();
        let mut host = Host::default();
        let mut api = Api::default();
        api.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("card-25-a", "available"), card("card-50-b", "available")],
            historyCards: vec![],
            nextPageToken: None,
        });
        controller.load(&mut api, &mut host, true, "zh-CN", false);
        let first = controller.available_cards()[0].clone();
        api.eligibility.push(QuotaResetCardEligibilityResult::Ok {
            usable: true,
            reason: "none".into(),
            isLegacyPlan: true,
            resetCode5h: true,
            resetCode7d: true,
        });
        controller.request_use_card(&first, &mut api, &mut host, true, "zh-CN");
        assert_eq!(controller.confirm_card().map(|c| c.id.as_str()), Some("card-25-a"));
        assert_eq!(controller.checking_card_id(), None);

        api.use_result = Some(QuotaResetCardUseResult::Ok {
            card: QuotaResetCard { status: "used".into(), usedAt: Some("2026-12-21T08:00:00.000Z".into()), ..first.clone() },
            quotaRefreshed: false,
        });
        api.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("card-50-b", "available")],
            historyCards: vec![card("card-25-a", "used")],
            nextPageToken: None,
        });
        controller.confirm_use_card(&mut api, &mut host, true, "zh-CN");
        assert_eq!(controller.submitting_use(), false);
        assert!(controller.confirm_card().is_none());
        assert_eq!(controller.available_cards().len(), 1);
        assert_eq!(controller.history_cards()[0].id, "card-25-a");
        assert_eq!(host.toasts.last().unwrap().variant, "success");
        assert_eq!(host.toasts.last().unwrap().title, "settings.quotaReset.toastSuccess");
        assert_eq!(host.quota_changed, 1);
        assert_eq!(api.use_calls[0], ("card-25-a".to_string(), Some("zh-CN".to_string())));
    }

    #[core::prelude::v1::test]
    fn handles_no_quota_reason_and_failed_use() {
        let mut controller = QuotaResetCardsController::new();
        let mut host = Host::default();
        let mut api = Api::default();
        api.list_results.push(QuotaResetCardsResult::Ok {
            availableCards: vec![card("a", "available")],
            historyCards: vec![],
            nextPageToken: None,
        });
        controller.load(&mut api, &mut host, true, "en", false);
        let first = controller.available_cards()[0].clone();
        api.eligibility.push(QuotaResetCardEligibilityResult::Ok {
            usable: false,
            reason: "no_quota_used".into(),
            isLegacyPlan: false,
            resetCode5h: true,
            resetCode7d: true,
        });
        controller.request_use_card(&first, &mut api, &mut host, true, "en");
        assert_eq!(controller.no_quota_card().map(|c| c.id.as_str()), Some("a"));
        assert!(controller.confirm_card().is_none());
        controller.dismiss_no_quota();
        assert!(controller.no_quota_card().is_none());

        api.eligibility.push(QuotaResetCardEligibilityResult::Ok {
            usable: true,
            reason: "none".into(),
            isLegacyPlan: false,
            resetCode5h: true,
            resetCode7d: true,
        });
        controller.request_use_card(&first, &mut api, &mut host, true, "en");
        api.use_result = Some(QuotaResetCardUseResult::Error { message: "boom".into(), status: None, errorCode: None });
        controller.confirm_use_card(&mut api, &mut host, true, "en");
        assert!(controller.confirm_card().is_some());
        assert_eq!(controller.submitting_use(), false);
        assert_eq!(host.toasts.last().unwrap().title, "settings.quotaReset.toastFailed");
        assert_eq!(host.toasts.last().unwrap().variant, "danger");
    }
}
