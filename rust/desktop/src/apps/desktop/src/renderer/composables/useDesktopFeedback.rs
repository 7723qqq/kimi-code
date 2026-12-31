//! Port of `apps/desktop/src/renderer/composables/useDesktopFeedback.ts` (547 lines).
//!
//! Vue refs, watchers and scope disposal become an injectable [`FeedbackHost`]
//! plus the state in [`DesktopFeedback`]; web API calls are injected as
//! [`FeedbackWebApi`]. The pure logic (contact persistence, the feedback-form
//! cache, popover close bookkeeping, the turn-rating / cancel / details state
//! machine and its telemetry) stays here.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use crate::apps::desktop::src::renderer::lib::feedbackReceipt::{CancelFlag, FeedbackAttachment};
use crate::apps::desktop::src::renderer::lib::feedbackTelemetry::{
    classify_feedback_client_error, FeedbackClientFailure, FeedbackErrorInput, KIMI_AUTH_REJECTED_CODE,
    KIMI_AUTH_REQUIRED_CODE,
};
use crate::packages::app_core::src::api::errors::{DaemonApiError, DaemonError};
use crate::packages::app_core::src::client::types::ChatTurn;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useDesktopFeedback.ts";
pub const TS_LINES: usize = 547;

pub const TS_FUNCTIONS: &[&str] = &["feedbackAccessFailureKey", "feedbackTurnTarget", "useDesktopFeedback"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("FeedbackAttachment", "type"),
    ("FeedbackForm", "type"),
    ("GlobalFeedbackTarget", "interface"),
    ("TurnFeedbackTarget", "interface"),
    ("ReplyFeedbackCloseReason", "type"),
    ("FeedbackRating", "type"),
    ("FEEDBACK_DESCRIPTION_LIMIT", "const"),
    ("feedbackAccessFailureKey", "function"),
    ("feedbackTurnTarget", "function"),
    ("useDesktopFeedback", "function"),
    ("DesktopFeedbackKey", "const"),
];

pub const FEEDBACK_DESCRIPTION_LIMIT: i64 = 2000;
pub const FEEDBACK_FORM_STALE_MS: i64 = 6 * 60 * 60 * 1000;
pub const FEEDBACK_FORM_CONFIG_NAME: &str = "feedback_form";
pub const FEEDBACK_CONTACT_MAX_LENGTH: usize = 254;
pub const FEEDBACK_CONTACT_STORAGE_KEY: &str = "kimi-web.feedback-contact-by-account";
pub const FEEDBACK_THANKS_MS: u64 = 2000;

/// `GlobalFeedbackTarget.source`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlobalFeedbackSource {
    #[default]
    UserMenu,
    Sidebar,
    Command,
    Menu,
}

impl GlobalFeedbackSource {
    pub fn as_str(self) -> &'static str {
        match self {
            GlobalFeedbackSource::UserMenu => "user_menu",
            GlobalFeedbackSource::Sidebar => "sidebar",
            GlobalFeedbackSource::Command => "command",
            GlobalFeedbackSource::Menu => "menu",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user_menu" => Some(GlobalFeedbackSource::UserMenu),
            "sidebar" => Some(GlobalFeedbackSource::Sidebar),
            "command" => Some(GlobalFeedbackSource::Command),
            "menu" => Some(GlobalFeedbackSource::Menu),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalFeedbackTarget {
    pub source: GlobalFeedbackSource,
    pub sessionId: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnFeedbackTarget {
    pub sessionId: String,
    pub turnId: String,
    pub replyId: String,
}

pub type ReplyFeedbackCloseReason = String;
pub const REPLY_FEEDBACK_CLOSE_REASON_VALUES: &[&str] = &[
    "submitted",
    "cancelled_rating",
    "switched_session",
    "left_chat",
    "opened_dialog",
    "dismissed",
    "error",
    "account_switched",
    "unmounted",
];

pub type FeedbackRating = String;
pub const FEEDBACK_RATING_VALUES: &[&str] = &["up", "down"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordedRating {
    pub rating: FeedbackRating,
    pub feedbackId: i64,
    pub status: Option<String>,
}

fn initial_status(rating: &str) -> Option<String> {
    if rating == "up" {
        Some("thanks".to_string())
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TurnFeedback {
    Saving { rating: FeedbackRating },
    Recorded { record: RecordedRating },
    Updating { record: RecordedRating },
}

impl TurnFeedback {
    pub fn record(&self) -> Option<&RecordedRating> {
        match self {
            TurnFeedback::Recorded { record } | TurnFeedback::Updating { record } => Some(record),
            TurnFeedback::Saving { .. } => None,
        }
    }
}

pub struct FeedbackAccount {
    pub controller: CancelFlag,
    pub turnStates: std::collections::BTreeMap<String, TurnFeedback>,
    pub thanksTimers: std::collections::BTreeMap<String, u64>,
    pub thanks_deadlines: std::collections::BTreeMap<String, (i64, i64)>,
    pub sessionUploads: std::collections::BTreeMap<String, CancelFlag>,
    pub identity: Option<String>,
    pub userId: Option<String>,
}

impl Default for FeedbackAccount {
    fn default() -> Self {
        Self {
            controller: CancelFlag::new(),
            turnStates: std::collections::BTreeMap::new(),
            thanksTimers: std::collections::BTreeMap::new(),
            thanks_deadlines: std::collections::BTreeMap::new(),
            sessionUploads: std::collections::BTreeMap::new(),
            identity: None,
            userId: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackFormCacheEntry {
    pub value: Option<FeedbackForm>,
    pub fetchedAt: Option<i64>,
    pub inflight: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BilingualLabel {
    pub zh: String,
    pub en: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackReason {
    pub id: String,
    pub label: BilingualLabel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuideUrl {
    pub en: Option<String>,
    pub zh: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackForm {
    pub version: i64,
    pub negative: Vec<FeedbackReason>,
    pub positive: Vec<FeedbackReason>,
    pub learn_more_url: Option<GuideUrl>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackContactParseResult {
    pub ok: bool,
    pub value: Option<String>,
}

pub const FEEDBACK_CONTACT_INVALID: FeedbackContactParseResult = FeedbackContactParseResult { ok: false, value: None };
pub const FEEDBACK_CONTACT_EMPTY: FeedbackContactParseResult = FeedbackContactParseResult { ok: true, value: None };

/// `parseFeedbackContact`: trim; empty is ok without a value; otherwise the
/// trimmed text must be 1..=254 characters and a zod-4 email.
pub fn parse_feedback_contact(raw: &str) -> FeedbackContactParseResult {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return FEEDBACK_CONTACT_EMPTY;
    }
    let length = trimmed.encode_utf16().count();
    if length == 0 || length > FEEDBACK_CONTACT_MAX_LENGTH || !is_zod_email(trimmed) {
        return FEEDBACK_CONTACT_INVALID;
    }
    FeedbackContactParseResult { ok: true, value: Some(trimmed.to_string()) }
}

/// zod 4.3.6 `z.email()`:
/// `/^(?!\.)(?!.*\.\.)([A-Za-z0-9_'+.-]*)[A-Za-z0-9_+-]@([A-Za-z0-9][A-Za-z0-9-]*\.)+[A-Za-z]{2,}$/`.
pub fn is_zod_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.starts_with('.') || value.contains("..") {
        return false;
    }
    let Some(last) = local.chars().last() else {
        return false;
    };
    if !(last.is_ascii_alphanumeric() || matches!(last, '_' | '+' | '-')) {
        return false;
    }
    if !local
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '\'' | '+' | '-' | '.'))
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let (tld, host_labels) = labels.split_last().unwrap();
    if tld.len() < 2 || !tld.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return false;
    }
    host_labels.iter().all(|label| {
        let mut chars = label.chars();
        match chars.next() {
            Some(first) if first.is_ascii_alphanumeric() => {}
            _ => return false,
        }
        chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    })
}

/// `feedbackReasonIdSchema`: `/^[a-z][a-z0-9_-]{0,63}$/`.
pub fn is_feedback_reason_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_' || *byte == b'-')
}

/// `guideUrl`: HTTPS-only URL, normalized; anything else is dropped.
pub fn normalize_guide_url(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    Some(url.as_str().to_string())
}

fn parse_reason(value: &Value) -> Option<FeedbackReason> {
    let object = value.as_object()?;
    let id = object.get("id")?.as_str()?;
    if !is_feedback_reason_id(id) {
        return None;
    }
    let label = object.get("label")?.as_object()?;
    let zh = label.get("zh")?.as_str()?.trim();
    let en = label.get("en")?.as_str()?.trim();
    if zh.is_empty() || en.is_empty() {
        return None;
    }
    Some(FeedbackReason { id: id.to_string(), label: BilingualLabel { zh: zh.to_string(), en: en.to_string() } })
}

fn parse_reason_list(value: Option<&Value>) -> Option<Vec<FeedbackReason>> {
    let items = value?.as_array()?;
    if items.len() > 12 {
        return None;
    }
    let reasons: Vec<FeedbackReason> = items.iter().map(parse_reason).collect::<Option<Vec<_>>>()?;
    let mut ids = std::collections::HashSet::new();
    if !reasons.iter().all(|reason| ids.insert(reason.id.clone())) {
        return None;
    }
    Some(reasons)
}

/// `feedbackFormSchema.safeParse(config).data ?? null`.
pub fn parse_feedback_form(value: &Value) -> Option<FeedbackForm> {
    let object = value.as_object()?;
    if object.get("version").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let reply_reasons = object.get("reply_reasons")?.as_object()?;
    let negative = parse_reason_list(reply_reasons.get("negative"))?;
    let positive = parse_reason_list(reply_reasons.get("positive"))?;
    let learn_more_url = object.get("learn_more_url").and_then(Value::as_object).map(|urls| GuideUrl {
        en: urls.get("en").and_then(Value::as_str).and_then(normalize_guide_url),
        zh: urls.get("zh").and_then(Value::as_str).and_then(normalize_guide_url),
    });
    Some(FeedbackForm { version: 1, negative, positive, learn_more_url })
}

/// `feedbackAccessFailureKey`.
pub fn feedback_access_failure_key(code: Option<i64>) -> Option<&'static str> {
    if code == Some(KIMI_AUTH_REJECTED_CODE) {
        Some("feedback.accessDenied")
    } else {
        None
    }
}

/// `feedbackAccessFailureKey` over the typed daemon error.
pub fn feedback_access_failure_key_for_error(error: &DaemonError) -> Option<&'static str> {
    match error {
        DaemonError::Api(api) if api.code.is_some() => feedback_access_failure_key(api.code),
        _ => None,
    }
}

/// `feedbackTurnTarget`.
pub fn feedback_turn_target(session_id: Option<&str>, turn: Option<&ChatTurn>) -> Option<TurnFeedbackTarget> {
    let session_id = session_id?;
    let turn = turn?;
    if turn.sourceTurnId.is_empty() || turn.sourceReplyId.is_empty() {
        return None;
    }
    Some(TurnFeedbackTarget {
        sessionId: session_id.to_string(),
        turnId: turn.sourceTurnId.clone(),
        replyId: turn.sourceReplyId.clone(),
    })
}

/// `turnFeedbackKey`: `JSON.stringify([sessionId, turnId, replyId])`.
pub fn turn_feedback_key(target: &TurnFeedbackTarget) -> String {
    json!([target.sessionId.clone(), target.turnId.clone(), target.replyId.clone()]).to_string()
}

/// Storage / clock / timers / telemetry / UI side effects the composable needs.
pub trait FeedbackHost {
    fn storage_get(&mut self, key: &str) -> Option<String>;
    fn storage_set(&mut self, key: &str, value: &str);
    fn storage_remove(&mut self, key: &str);
    fn now_ms(&self) -> i64;
    fn set_timeout(&mut self, delay_ms: u64) -> u64;
    fn clear_timeout(&mut self, handle: u64);
    fn track(&mut self, event: &str, properties: &Value);
    fn open_login(&mut self);
    fn open_host_login(&mut self, host_id: &str);
    fn show_feedback_error(&mut self, failure_key: &str, cancel: &CancelFlag);
    fn show_feedback_receipt(&mut self, request: &FeedbackReceiptRequest);
    /// `getDeviceApi(host).getClientConfig(...)` can throw for an unavailable
    /// host; the request then resolves to null without touching the cache.
    fn client_config_available(&self, host: Option<&str>) -> bool {
        let _ = host;
        true
    }
}

#[derive(Default)]
pub struct DesktopFeedbackHost {
    pub storage: std::collections::BTreeMap<String, String>,
    pub next_timer: u64,
    pub active_timers: std::collections::BTreeSet<u64>,
    pub last_login_host: Option<String>,
    pub login_opened: bool,
    pub last_error: Option<String>,
    pub receipts: Vec<i64>,
}

impl FeedbackHost for DesktopFeedbackHost {
    fn storage_get(&mut self, key: &str) -> Option<String> {
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        match crate::apps::desktop::src::main::app::ui_state::load_ui_state_strict(&path) {
            Ok(state) => state.get(key).and_then(Value::as_str).map(str::to_string),
            Err(error) => { self.last_error = Some(error.to_string()); None }
        }
    }
    fn storage_set(&mut self, key: &str, value: &str) {
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        match crate::apps::desktop::src::main::app::ui_state::write_ui_state_strict(&[(key.to_string(), Some(json!(value)))], &path) {
            Ok(()) => { self.storage.insert(key.to_string(), value.to_string()); }
            Err(error) => { self.last_error = Some(error.to_string()); crate::diagnostics::log::warn(&format!("Feedback contact persistence failed: {error}")); }
        }
    }
    fn storage_remove(&mut self, key: &str) {
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        match crate::apps::desktop::src::main::app::ui_state::write_ui_state_strict(&[(key.to_string(), None)], &path) {
            Ok(()) => { self.storage.remove(key); }
            Err(error) => { self.last_error = Some(error.to_string()); crate::diagnostics::log::warn(&format!("Feedback contact persistence failed: {error}")); }
        }
    }
    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
    fn set_timeout(&mut self, _delay_ms: u64) -> u64 {
        self.next_timer += 1;
        let id = self.next_timer;
        self.active_timers.insert(id);
        id
    }
    fn clear_timeout(&mut self, handle: u64) {
        self.active_timers.remove(&handle);
    }
    fn track(&mut self, event: &str, properties: &Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(
            event,
            properties.clone(),
        );
    }
    fn open_login(&mut self) {
        self.login_opened = true;
        if let Ok(http) = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http() { crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::request_login(&http, None); }
    }
    fn open_host_login(&mut self, host_id: &str) {
        self.last_login_host = Some(host_id.to_string());
        if let Ok(http) = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http() { crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::request_login(&http, Some(host_id)); }
    }
    fn show_feedback_error(&mut self, failure_key: &str, cancel: &CancelFlag) {
        if cancel.is_aborted() { return; }
        self.last_error = Some(failure_key.to_string());
        crate::apps::desktop::src::renderer::lib::feedbackReceipt::show_feedback_error(
            std::sync::Arc::new(crate::apps::desktop::src::renderer::lib::feedbackReceipt::DesktopFeedbackToastHost::default()),
            &crate::apps::desktop::src::renderer::lib::feedbackReceipt::DesktopFeedbackTranslator(crate::app::ui_state::initial_locale()), failure_key, cancel,
        );
    }
    fn show_feedback_receipt(&mut self, request: &FeedbackReceiptRequest) {
        if request.signal.is_aborted() { return; }
        let result = (|| {
            let http = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().map_err(|error| error.message())?;
            let session_id = request.attachments.iter().find_map(|item| if let FeedbackAttachment::Session { session_id } = item { Some(session_id.clone()) } else { None });
            let primary = request.signal.primary.clone().unwrap_or_default();
            let (signal, bindings) = match &request.signal.secondary { Some(secondary) => primary.linked(secondary), None => (primary, Vec::new()) };
            let route_host = if request.global_feedback { None } else { request.host_id.clone() };
            let user_id = crate::apps::desktop::src::renderer::lib::feedbackReceipt::native_feedback_account_id(&http, route_host.as_deref(), &signal)?;
            let receipt = crate::apps::desktop::src::renderer::lib::feedbackReceipt::start_native_feedback_receipt(http, request.feedback_id, request.attachments.clone(), session_id, request.host_id.clone(), route_host, request.global_feedback, user_id, signal, crate::app::ui_state::initial_locale());
            receipt.bind_cancellation(bindings);
            if !request.global_feedback { receipt.show_submitted(Vec::new()); }
            Ok::<(), String>(())
        })();
        match result { Ok(()) => { self.receipts.push(request.feedback_id); }, Err(error) => { self.last_error = Some(error); self.show_feedback_error("feedback.globalSubmitFailed", &request.signal.primary.clone().unwrap_or_default()); } }
    }
}

/// `AbortSignal.any([...])` over [`CancelFlag`]s: aborted when any input is.
#[derive(Clone, Default)]
pub struct FeedbackSignal {
    pub primary: Option<CancelFlag>,
    pub secondary: Option<CancelFlag>,
}

impl FeedbackSignal {
    pub fn from_flag(flag: CancelFlag) -> Self {
        Self { primary: Some(flag), secondary: None }
    }

    pub fn combined(primary: CancelFlag, secondary: Option<CancelFlag>) -> Self {
        Self { primary: Some(primary), secondary }
    }

    pub fn is_aborted(&self) -> bool {
        self.primary.as_ref().map(CancelFlag::is_aborted).unwrap_or(false)
            || self.secondary.as_ref().map(CancelFlag::is_aborted).unwrap_or(false)
    }
}

#[derive(Clone)]
pub struct FeedbackReceiptRequest {
    pub feedback_id: i64,
    pub attachments: Vec<FeedbackAttachment>,
    pub signal: FeedbackSignal,
    pub host_id: Option<String>,
    pub authorize_session: Option<AuthorizeSessionRequest>,
    pub global_feedback: bool,
}

/// What `authorizeSession` must prove before the session upload proceeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorizeSessionCheck {
    /// Global feedback: the submitter must be the host's signed-in user.
    Submitter(Option<String>),
    /// Turn details: the account must still own the existing rating.
    OwnsExisting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizeSessionRequest {
    pub session_id: String,
    pub host: String,
    pub check: AuthorizeSessionCheck,
}

/// One failed daemon call, shaped so it can be classified by
/// `classifyFeedbackClientError`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackCallError {
    pub name: Option<String>,
    pub code: Option<i64>,
    pub is_api: bool,
    pub is_network: bool,
    pub is_timeout: bool,
    pub status: Option<u16>,
}

impl FeedbackCallError {
    pub fn api(code: i64) -> Self {
        Self { is_api: true, code: Some(code), ..Default::default() }
    }

    pub fn network(status: Option<u16>, timeout: bool) -> Self {
        Self { is_network: true, is_timeout: timeout, status, ..Default::default() }
    }

    pub fn to_error_input(&self, signal_aborted: bool) -> FeedbackErrorInput {
        FeedbackErrorInput {
            signal_aborted,
            error_name: self.name.clone(),
            is_error_object: self.name.is_some(),
            api_error_code: self.code,
            is_api_error: self.is_api,
            is_network_error: self.is_network,
            is_timeout_error: self.is_timeout,
            network_status: self.status,
        }
    }

    pub fn access_failure_key(&self) -> Option<&'static str> {
        if self.is_api {
            feedback_access_failure_key(self.code)
        } else {
            None
        }
    }
}

/// The `getKimiWebApi()` calls the composable performs.
pub trait FeedbackWebApi {
    fn create_feedback(&mut self, body: &Value) -> Result<i64, FeedbackCallError>;
    fn update_feedback(&mut self, feedback_id: i64, body: &Value, session_id: Option<&str>) -> Result<(), FeedbackCallError>;
    fn get_user_info(&mut self) -> Result<Option<String>, FeedbackCallError>;
}

#[derive(Default)]
pub struct DesktopFeedbackWebApi;

impl DesktopFeedbackWebApi {
    fn session_route(path: &str, session_id: Option<&str>) -> Result<String, FeedbackCallError> {
        let http = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().map_err(|_| FeedbackCallError::network(None, false))?;
        Ok(match session_id.and_then(|session| http.host_router.ownerOf(session)) {
            Some(host) => format!("/api/v1/hosts/{}/proxy{path}", crate::pathEncoding::url_escape_segment(&host)),
            None => path.to_string(),
        })
    }

    fn request(method: &str, path: &str, body: Option<Value>) -> Result<Value, FeedbackCallError> {
        crate::apps::desktop::src::renderer::lib::daemonConnection::request(method, path, body).map_err(|error| {
            match error {
                crate::packages::app_core::src::api::errors::DaemonError::Api(error) => FeedbackCallError { name: Some("DaemonApiError".into()), code: error.code, is_api: true, ..Default::default() },
                crate::packages::app_core::src::api::errors::DaemonError::Network(error) => FeedbackCallError::network(error.status.map(|status| status as u16), error.message.to_ascii_lowercase().contains("timed out")),
                _ => FeedbackCallError::network(None, false),
            }
        })
    }

    fn invalid_response() -> FeedbackCallError {
        FeedbackCallError { name: Some("InvalidResponse".into()), ..Default::default() }
    }
}

impl FeedbackWebApi for DesktopFeedbackWebApi {
    fn create_feedback(&mut self, body: &Value) -> Result<i64, FeedbackCallError> {
        let session = (body["kind"].as_str() == Some("turn")).then(|| body["session_id"].as_str()).flatten();
        let path = Self::session_route("/api/v1/feedback", session)?;
        Self::request("POST", &path, Some(body.clone()))?["feedback_id"].as_i64().filter(|id| *id > 0).ok_or_else(Self::invalid_response)
    }

    fn update_feedback(&mut self, feedback_id: i64, body: &Value, session_id: Option<&str>) -> Result<(), FeedbackCallError> {
        let path = Self::session_route(&format!("/api/v1/feedback/{feedback_id}"), session_id)?;
        let value = Self::request("PATCH", &path, Some(body.clone()))?;
        if value["feedback_id"].as_i64() == Some(feedback_id) { Ok(()) } else { Err(Self::invalid_response()) }
    }

    fn get_user_info(&mut self) -> Result<Option<String>, FeedbackCallError> {
        let value = Self::request("GET", "/api/v1/oauth/userinfo", None)?;
        match value["kind"].as_str() {
            Some("ok") => value["userInfo"]["userId"].as_str().map(|id| Some(id.to_string())).ok_or_else(Self::invalid_response),
            Some("error") => Ok(None),
            _ => Err(Self::invalid_response()),
        }
    }
}

fn safe_get_json(host: &mut dyn FeedbackHost, key: &str) -> Option<Value> {
    let raw = host.storage_get(key)?;
    serde_json::from_str(&raw).ok()
}

fn safe_set_json(host: &mut dyn FeedbackHost, key: &str, value: &Value) {
    if let Ok(text) = serde_json::to_string(value) {
        host.storage_set(key, &text);
    }
}

/// `readSavedContacts`: only an object of string values counts.
pub fn read_saved_contacts(host: &mut dyn FeedbackHost) -> std::collections::BTreeMap<String, String> {
    let mut contacts = std::collections::BTreeMap::new();
    if let Some(Value::Object(object)) = safe_get_json(host, FEEDBACK_CONTACT_STORAGE_KEY) {
        for (key, value) in object {
            if let Value::String(text) = value {
                contacts.insert(key, text);
            }
        }
    }
    contacts
}

/// `loadSavedContact`.
pub fn load_saved_contact(host: &mut dyn FeedbackHost, account_id: Option<&str>) -> String {
    let Some(account_id) = account_id.filter(|id| !id.is_empty()) else {
        return String::new();
    };
    let Some(stored) = read_saved_contacts(host).get(account_id).cloned() else {
        return String::new();
    };
    match parse_feedback_contact(&stored) {
        FeedbackContactParseResult { ok: true, value: Some(value) } => value,
        _ => String::new(),
    }
}

/// `persistSavedContact`.
pub fn persist_saved_contact(host: &mut dyn FeedbackHost, account_id: Option<&str>, contact: Option<&str>) {
    let Some(account_id) = account_id.filter(|id| !id.is_empty()) else {
        return;
    };
    let mut contacts = read_saved_contacts(host);
    let trimmed = contact.map(str::trim).unwrap_or("");
    if trimmed.is_empty() {
        if !contacts.contains_key(account_id) {
            return;
        }
        contacts.remove(account_id);
        if contacts.is_empty() {
            host.storage_remove(FEEDBACK_CONTACT_STORAGE_KEY);
        } else {
            safe_set_json(host, FEEDBACK_CONTACT_STORAGE_KEY, &json!(contacts));
        }
        return;
    }
    let parsed = parse_feedback_contact(trimmed);
    let Some(value) = parsed.value.filter(|_| parsed.ok) else {
        return;
    };
    if contacts.get(account_id) == Some(&value) {
        return;
    }
    contacts.insert(account_id.to_string(), value);
    safe_set_json(host, FEEDBACK_CONTACT_STORAGE_KEY, &json!(contacts));
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalFeedbackInput {
    pub source: GlobalFeedbackSource,
    pub category: String,
    pub content: String,
    pub contact: Option<String>,
    pub session_id: Option<String>,
}

/// `createFeedback({ ...input, client, upload_session, upload_logs })`.
pub fn global_feedback_body(input: &GlobalFeedbackInput, client_is_desktop: bool, upload_session: bool, upload_logs: bool) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("kind".into(), json!("global"));
    body.insert("source".into(), json!(input.source.as_str()));
    body.insert("category".into(), json!(input.category.clone()));
    body.insert("content".into(), json!(input.content.clone()));
    if let Some(contact) = &input.contact {
        body.insert("contact".into(), json!(contact));
    }
    if let Some(session_id) = &input.session_id {
        body.insert("session_id".into(), json!(session_id));
    }
    body.insert("client".into(), json!(if client_is_desktop { "desktop" } else { "web" }));
    body.insert("upload_session".into(), json!(upload_session));
    body.insert("upload_logs".into(), json!(upload_logs));
    Value::Object(body)
}

/// `createFeedback({ kind: 'turn', ... })`.
pub fn turn_feedback_body(target: &TurnFeedbackTarget, rating: &str, client_is_desktop: bool) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("kind".into(), json!("turn"));
    body.insert("session_id".into(), json!(target.sessionId.clone()));
    body.insert("turn_id".into(), json!(target.turnId.clone()));
    body.insert("reply_id".into(), json!(target.replyId.clone()));
    body.insert("rating".into(), json!(rating));
    body.insert("client".into(), json!(if client_is_desktop { "desktop" } else { "web" }));
    Value::Object(body)
}

/// `updateFeedback(id, { kind: 'cancel' }, sessionId)`.
pub fn cancel_update_body() -> Value {
    json!({ "kind": "cancel" })
}

/// `base()` of `feedback_submit_result` for a global submission.
pub fn global_submit_base(duration_ms: i64, upload_session: bool, upload_logs: bool, media_count: usize, session_id: Option<&str>, host_kind: &str) -> Value {
    let mut base = serde_json::Map::new();
    base.insert("kind".into(), json!("global"));
    base.insert("duration_ms".into(), json!(duration_ms));
    base.insert("upload_session".into(), json!(upload_session));
    base.insert("upload_logs".into(), json!(upload_logs));
    base.insert("media_count".into(), json!(media_count));
    if let Some(session_id) = session_id {
        base.insert("session_id".into(), json!(session_id));
    }
    base.insert("host_kind".into(), json!(host_kind));
    Value::Object(base)
}

/// `host_kind` of a global submission: no session attachment is `none`, an
/// attached session on the local host is `local`, otherwise `ssh`.
pub fn global_host_kind(has_session_attachment: bool, session_host: Option<&str>) -> &'static str {
    if !has_session_attachment {
        "none"
    } else if session_host.is_none() {
        "local"
    } else {
        "ssh"
    }
}

/// `base(feedbackId?)` of `reply_feedback_action`.
pub fn reply_feedback_base(action: &str, duration_ms: i64, target: &TurnFeedbackTarget, host_kind: &str, feedback_id: Option<i64>) -> Value {
    let mut base = serde_json::Map::new();
    base.insert("action".into(), json!(action));
    base.insert("duration_ms".into(), json!(duration_ms));
    base.insert("session_id".into(), json!(target.sessionId.clone()));
    base.insert("turn_id".into(), json!(target.turnId.clone()));
    base.insert("reply_id".into(), json!(target.replyId.clone()));
    base.insert("host_kind".into(), json!(host_kind));
    if let Some(feedback_id) = feedback_id {
        base.insert("feedback_id".into(), json!(feedback_id));
    }
    Value::Object(base)
}

/// Which action a rating click performs against the current recorded state.
pub fn rating_action(current: Option<&FeedbackRating>, rating: &str) -> String {
    match current {
        Some(previous) if previous == rating => "cancel".to_string(),
        _ => rating.to_string(),
    }
}

/// Outcome properties appended to a telemetry event.
pub fn outcome_props(outcome: &str, classified: Option<&FeedbackClientFailure>) -> Value {
    let mut props = serde_json::Map::new();
    props.insert("outcome".into(), json!(outcome));
    if let Some(classified) = classified {
        props.insert("error_class".into(), json!(classified.error_class.clone()));
        if let Some(error_code) = &classified.error_code {
            props.insert("error_code".into(), json!(error_code));
        }
        if let Some(http_status) = classified.http_status {
            props.insert("http_status".into(), json!(http_status));
        }
    }
    Value::Object(props)
}

pub fn failed_outcome(classified: &FeedbackClientFailure) -> &'static str {
    if classified.error_class == "aborted" {
        "aborted"
    } else {
        "failed"
    }
}

fn aborted_failure() -> FeedbackClientFailure {
    FeedbackClientFailure { error_class: "aborted".into(), ..Default::default() }
}

fn merge_objects(base: Value, extra: Value) -> Value {
    let mut merged = match base {
        Value::Object(map) => map,
        other => return other,
    };
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            merged.insert(key, value);
        }
    }
    Value::Object(merged)
}

fn with_feedback_id(value: Value, feedback_id: Option<i64>) -> Value {
    match (value, feedback_id) {
        (Value::Object(mut map), Some(id)) => {
            map.insert("feedback_id".into(), json!(id));
            Value::Object(map)
        }
        (value, _) => value,
    }
}

/// `base()` of `feedback_submit_result` for a details submission.
pub fn details_submit_base(duration_ms: i64, include_session: bool, target: &TurnFeedbackTarget, host: Option<&str>, feedback_id: i64) -> Value {
    let mut base = serde_json::Map::new();
    base.insert("kind".into(), json!("turn_details"));
    base.insert("duration_ms".into(), json!(duration_ms));
    base.insert("upload_session".into(), json!(include_session));
    base.insert("session_id".into(), json!(target.sessionId.clone()));
    base.insert("host_kind".into(), json!(if host.is_none() { "local" } else { "ssh" }));
    base.insert("feedback_id".into(), json!(feedback_id));
    Value::Object(base)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackDetails {
    pub reasons: Vec<String>,
    pub content: String,
    pub contact: Option<String>,
    pub include_session: bool,
}

/// `updateFeedback(id, { kind: 'details', ... }, sessionId)` body.
pub fn details_update_body(details: &FeedbackDetails) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("kind".into(), json!("details"));
    body.insert("reasons".into(), json!(details.reasons.clone()));
    let content = details.content.trim();
    if !content.is_empty() {
        body.insert("content".into(), json!(content));
    }
    if let Some(contact) = details.contact.as_deref().map(str::trim).filter(|contact| !contact.is_empty()) {
        body.insert("contact".into(), json!(contact));
    }
    body.insert("upload_session".into(), json!(details.include_session));
    Value::Object(body)
}

pub struct DesktopFeedback<H: FeedbackHost> {
    pub host: H,
    pub accounts: std::collections::BTreeMap<Option<String>, FeedbackAccount>,
    pub form_cache: std::collections::BTreeMap<Option<String>, FeedbackFormCacheEntry>,
    pub account_epoch: u64,
    pub active_account_id: Option<String>,
    pub active_popover: Option<(String, TurnFeedbackTarget)>,
    pub popover_close_meta: Option<(String, String, Option<i64>)>,
    pub signed_in: bool,
    pub host_accounts: std::collections::BTreeMap<String, String>,
    pub host_user_ids: std::collections::BTreeMap<String, String>,
    pub session_hosts: std::collections::BTreeMap<String, String>,
    pub is_desktop: bool,
    form_request_seq: u64,
}

fn account_key(host_id: Option<&str>) -> Option<String> {
    host_id.map(str::to_string)
}

impl<H: FeedbackHost> DesktopFeedback<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            accounts: std::collections::BTreeMap::new(),
            form_cache: std::collections::BTreeMap::new(),
            account_epoch: 0,
            active_account_id: None,
            active_popover: None,
            popover_close_meta: None,
            signed_in: true,
            host_accounts: std::collections::BTreeMap::new(),
            host_user_ids: std::collections::BTreeMap::new(),
            session_hosts: std::collections::BTreeMap::new(),
            is_desktop: true,
            form_request_seq: 0,
        }
    }

    pub fn session_host(&self, session_id: &str) -> Option<String> {
        self.session_hosts.get(session_id).cloned()
    }

    pub fn host_user_id(&self, host_id: &str) -> Option<String> {
        self.host_user_ids.get(host_id).cloned()
    }

    fn elapsed(&self, started_at: i64) -> i64 {
        self.host.now_ms() - started_at
    }

    fn track_with(&mut self, event: &str, properties: Value) {
        self.host.track(event, &properties);
    }

    pub fn account_for(&mut self, host_id: Option<&str>) -> &mut FeedbackAccount {
        self.accounts.entry(account_key(host_id)).or_default()
    }

    /// `resolveHostIdentity`: cache the host's user id on the account.
    pub fn resolve_host_identity(&mut self, host_id: &str) -> Option<String> {
        let id = self.host_user_id(host_id);
        let account = self.account_for(Some(host_id));
        if let Some(id) = &id {
            account.identity = Some(id.clone());
            account.userId = Some(id.clone());
        }
        id
    }

    pub fn clear_account_state(&mut self, host_id: Option<&str>) {
        let key = account_key(host_id);
        self.form_cache.remove(&key);
        if host_id.is_none() {
            self.account_epoch += 1;
        }
        if !self.accounts.contains_key(&key) {
            return;
        }
        {
            let account = self.accounts.get(&key).unwrap();
            account.controller.abort();
            for upload in account.sessionUploads.values() {
                upload.abort();
            }
        }
        let active_in_account = match (&self.active_popover, self.accounts.get(&key)) {
            (Some((active_key, _)), Some(account)) => account.turnStates.contains_key(active_key),
            _ => false,
        };
        if active_in_account {
            self.close_popover(None, "account_switched");
        }
        let handles: Vec<u64> = self
            .accounts
            .get(&key)
            .map(|account| account.thanksTimers.values().copied().collect())
            .unwrap_or_default();
        for handle in handles {
            self.host.clear_timeout(handle);
        }
        self.accounts.remove(&key);
    }

    /// The `watch([signedIn, accountId])` handler.
    pub fn on_auth_change(&mut self, signed_in: bool, account_id: Option<&str>, was_signed_in: bool) {
        self.signed_in = signed_in;
        if !signed_in {
            self.active_account_id = None;
            self.clear_account_state(None);
            return;
        }
        if !was_signed_in {
            self.form_cache.remove(&None);
        }
        if let Some(account_id) = account_id {
            if let Some(active) = &self.active_account_id {
                if active != account_id {
                    self.clear_account_state(None);
                }
            }
            self.active_account_id = Some(account_id.to_string());
        }
    }

    /// The `watch(hostAccounts)` handler: a signed-out host is cleared.
    pub fn on_host_accounts_change(&mut self, hosts: &std::collections::BTreeMap<String, String>) {
        self.host_accounts = hosts.clone();
        let mut keys: Vec<Option<String>> = self.accounts.keys().cloned().collect();
        for key in self.form_cache.keys() {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        for host_id in keys {
            let Some(host_id) = host_id else { continue };
            if hosts.get(&host_id).map(String::as_str) == Some("signedOut") {
                self.clear_account_state(Some(&host_id));
            }
        }
    }

    /// `onScopeDispose`.
    pub fn dispose(&mut self) {
        let host_ids: Vec<Option<String>> = self.accounts.keys().cloned().collect();
        for host_id in host_ids {
            self.clear_account_state(host_id.as_deref());
        }
        self.form_cache.clear();
    }

    pub fn state(&self, target: Option<&TurnFeedbackTarget>) -> Option<TurnFeedback> {
        let target = target?;
        let host = self.session_host(&target.sessionId);
        let account = self.accounts.get(&host)?;
        let key = turn_feedback_key(target);
        let mut state = account.turnStates.get(&key)?.clone();
        if let TurnFeedback::Recorded { record } = &mut state {
            if account.thanks_deadlines.get(&key).is_some_and(|(feedback_id, deadline)| *feedback_id == record.feedbackId && self.host.now_ms() >= *deadline) { record.status = None; }
        }
        Some(state)
    }

    pub fn is_popover_open(&self, target: Option<&TurnFeedbackTarget>) -> bool {
        match (target, &self.active_popover) {
            (Some(target), Some((key, _))) => *key == turn_feedback_key(target),
            _ => false,
        }
    }

    pub fn form_host(&self, session_id: Option<&str>) -> Option<String> {
        session_id.and_then(|session_id| self.session_host(session_id))
    }

    pub fn saved_contact(&mut self, session_id: Option<&str>) -> String {
        let Some(host) = self.form_host(session_id) else {
            if !self.signed_in {
                return String::new();
            }
            let account = self.active_account_id.clone();
            return load_saved_contact(&mut self.host, account.as_deref());
        };
        if self.host_accounts.get(&host).map(String::as_str) == Some("signedOut") {
            return String::new();
        }
        if self.accounts.get(&Some(host.clone())).map(|account| account.identity.is_none()).unwrap_or(true) {
            self.resolve_host_identity(&host);
        }
        let user_id = self.accounts.get(&Some(host)).and_then(|account| account.userId.clone());
        load_saved_contact(&mut self.host, user_id.as_deref())
    }

    pub fn host_kind(&self, session_id: Option<&str>) -> &'static str {
        match session_id {
            None => "none",
            Some(session_id) => {
                if self.session_host(session_id).is_none() {
                    "local"
                } else {
                    "ssh"
                }
            }
        }
    }

    pub fn peek_form(&self, session_id: Option<&str>) -> Option<FeedbackForm> {
        let host = self.form_host(session_id);
        self.form_cache.get(&host).and_then(|entry| entry.value.clone())
    }

    /// Start a `revalidateForm` request; returns the id of an in-flight one.
    /// When the host's device API is unavailable the request resolves to null
    /// immediately and the cache is left untouched.
    pub fn revalidate_form(&mut self, host: Option<&str>) -> u64 {
        self.begin_form_revalidation(host)
    }

    pub fn begin_form_revalidation(&mut self, host: Option<&str>) -> u64 {
        let key = account_key(host);
        if let Some(existing) = self.form_cache.get(&key).and_then(|entry| entry.inflight) {
            return existing;
        }
        self.form_request_seq += 1;
        let request = self.form_request_seq;
        if !self.host.client_config_available(host) {
            return request;
        }
        let entry = self.form_cache.entry(key).or_default();
        entry.inflight = Some(request);
        request
    }

    /// The resolution tail of `revalidateForm`: only the request that started
    /// the in-flight one may apply its result.
    pub fn apply_form_revalidation(&mut self, host: Option<&str>, request: u64, parsed: Option<&Value>) {
        let key = account_key(host);
        let now = self.host.now_ms();
        let Some(entry) = self.form_cache.get_mut(&key) else {
            return;
        };
        if entry.inflight != Some(request) {
            return;
        }
        entry.inflight = None;
        let parsed = match parsed {
            Some(value) => parse_feedback_form(value),
            None => None,
        };
        match parsed {
            Some(form) => {
                entry.value = Some(form);
                entry.fetchedAt = Some(now);
            }
            None => {
                if entry.value.is_none() {
                    self.form_cache.remove(&key);
                }
            }
        }
    }

    /// `loadForm`: a cached value is returned even when stale (a background
    /// revalidation starts); a missing value starts a request and yields null.
    pub fn load_form(&mut self, session_id: Option<&str>) -> Option<FeedbackForm> {
        let host = self.form_host(session_id);
        let key = host.clone();
        let Some(entry) = self.form_cache.get(&key).cloned() else {
            self.begin_form_revalidation(host.as_deref());
            return None;
        };
        let Some(value) = entry.value else {
            self.begin_form_revalidation(host.as_deref());
            return None;
        };
        let stale = match entry.fetchedAt {
            None => true,
            Some(fetched_at) => self.host.now_ms() - fetched_at >= FEEDBACK_FORM_STALE_MS,
        };
        if stale {
            self.begin_form_revalidation(host.as_deref());
        }
        Some(value)
    }

    pub fn prefetch_allowed(&self, session_id: Option<&str>) -> bool {
        match self.form_host(session_id) {
            None => self.signed_in,
            Some(host) => self.host_accounts.get(&host).map(String::as_str) != Some("signedOut"),
        }
    }

    /// `prefetchForm`.
    pub fn prefetch_form(&mut self, session_id: Option<&str>) {
        if !self.prefetch_allowed(session_id) {
            return;
        }
        let _ = self.load_form(session_id);
    }

    fn recorded_feedback_id(&self, target: &TurnFeedbackTarget, key: &str) -> Option<i64> {
        let host = self.session_host(&target.sessionId);
        self.accounts.get(&host)?.turnStates.get(key)?.record().map(|record| record.feedbackId)
    }

    pub fn close_popover(&mut self, target: Option<&TurnFeedbackTarget>, reason: &str) {
        let Some((key, active_target)) = self.active_popover.clone() else {
            return;
        };
        if let Some(target) = target {
            if key != turn_feedback_key(target) {
                return;
            }
        }
        let feedback_id = self.recorded_feedback_id(&active_target, &key);
        self.popover_close_meta = Some((key, reason.to_string(), feedback_id));
        self.active_popover = None;
    }

    pub fn consume_popover_close(&mut self, target: &TurnFeedbackTarget) -> (String, Option<i64>) {
        let key = turn_feedback_key(target);
        if let Some((meta_key, reason, feedback_id)) = self.popover_close_meta.clone() {
            if meta_key == key {
                self.popover_close_meta = None;
                return (reason, feedback_id);
            }
        }
        ("unmounted".to_string(), self.recorded_feedback_id(target, &key))
    }

    pub fn require_login(&mut self, session_id: Option<&str>) -> bool {
        let host = session_id.and_then(|session_id| self.session_host(session_id));
        let allowed = match &host {
            None => self.signed_in,
            Some(host) => self.host_accounts.get(host).map(String::as_str) != Some("signedOut"),
        };
        if allowed {
            return true;
        }
        self.close_popover(None, "account_switched");
        match host {
            None => self.host.open_login(),
            Some(host) => self.host.open_host_login(&host),
        }
        false
    }

    pub fn handle_login_error(&mut self, error: &FeedbackCallError, session_id: Option<&str>) -> bool {
        if !error.is_api || error.code != Some(KIMI_AUTH_REQUIRED_CODE) {
            return false;
        }
        self.close_popover(None, "error");
        match session_id.and_then(|session_id| self.session_host(session_id)) {
            None => self.host.open_login(),
            Some(host) => self.host.open_host_login(&host),
        }
        true
    }

    /// `ownsExistingRating`: a changed host user id clears the account and
    /// refuses ownership.
    pub fn owns_existing_rating(&mut self, host_id: &str) -> bool {
        let current = self.host_user_id(host_id);
        let (aborted, initial) = match self.accounts.get(&Some(host_id.to_string())) {
            Some(account) => (account.controller.is_aborted(), account.identity.clone()),
            None => (false, None),
        };
        if aborted {
            return false;
        }
        if let (Some(initial), Some(current)) = (&initial, &current) {
            if initial != current {
                self.clear_account_state(Some(host_id));
                return false;
            }
        }
        if let Some(current) = current {
            let account = self.account_for(Some(host_id));
            account.identity = Some(current.clone());
            account.userId = Some(current);
        }
        true
    }

    /// `authorizeSession` of the receipt: returns the host signal only when the
    /// check passes.
    pub fn authorize_session(&mut self, request: &AuthorizeSessionRequest, api: &mut dyn FeedbackWebApi) -> Option<CancelFlag> {
        if !self.require_login(Some(&request.session_id))
            || self.host_accounts.get(&request.host).map(String::as_str) == Some("signedOut")
        {
            return None;
        }
        let host = request.host.clone();
        let host_signal = self.account_for(Some(&host)).controller.clone();
        match &request.check {
            AuthorizeSessionCheck::Submitter(submitter) => {
                let user_id = submitter
                    .clone()
                    .or_else(|| self.active_account_id.clone())
                    .or_else(|| api.get_user_info().ok().flatten());
                match user_id {
                    Some(id) if self.host_user_id(&host).as_deref() == Some(id.as_str()) => Some(host_signal),
                    _ => None,
                }
            }
            AuthorizeSessionCheck::OwnsExisting => {
                if self.owns_existing_rating(&host) {
                    Some(host_signal)
                } else {
                    None
                }
            }
        }
    }

    pub fn expire_status(&mut self, host: Option<&str>, key: &str, feedback_id: i64) {
        let previous = self.account_for(host).thanksTimers.remove(key);
        if let Some(handle) = previous {
            self.host.clear_timeout(handle);
        }
        let handle = self.host.set_timeout(FEEDBACK_THANKS_MS);
        let deadline = self.host.now_ms().saturating_add(FEEDBACK_THANKS_MS as i64);
        let account = self.account_for(host);
        account.thanksTimers.insert(key.to_string(), handle);
        account.thanks_deadlines.insert(key.to_string(), (feedback_id, deadline));
    }

    /// The timer callback: drop `thanks` when the record is unchanged.
    pub fn on_thanks_timer(&mut self, host: Option<&str>, key: &str, feedback_id: i64) {
        let account = self.account_for(host);
        if let Some(TurnFeedback::Recorded { record }) = account.turnStates.get(key).cloned() {
            if record.feedbackId == feedback_id {
                account.turnStates.insert(
                    key.to_string(),
                    TurnFeedback::Recorded { record: RecordedRating { status: None, ..record } },
                );
            }
        }
        account.thanksTimers.remove(key);
        account.thanks_deadlines.remove(key);
    }

    /// `chooseRating`: the rating / cancel state machine.
    pub fn choose_rating(&mut self, target: &TurnFeedbackTarget, rating: &str, api: &mut dyn FeedbackWebApi) {
        let started_at = self.host.now_ms();
        let host = self.session_host(&target.sessionId);
        let host_kind = if host.is_none() { "local" } else { "ssh" };
        let key = turn_feedback_key(target);
        let initial = self.state(Some(target));
        let initial_record = initial.as_ref().and_then(TurnFeedback::record).cloned();
        let action = rating_action(initial_record.as_ref().map(|record| &record.rating), rating);

        if !self.require_login(Some(&target.sessionId)) {
            let base = reply_feedback_base(&action, self.elapsed(started_at), target, host_kind, initial_record.as_ref().map(|record| record.feedbackId));
            self.track_with("reply_feedback_action", merge_objects(base, outcome_props("blocked", None)));
            return;
        }
        if let Some(host) = &host {
            if self.accounts.get(&Some(host.clone())).map(|account| account.identity.is_none()).unwrap_or(true) {
                self.resolve_host_identity(host);
            }
        }
        let signal = self.account_for(host.as_deref()).controller.clone();
        let current = self.accounts.get(&account_key(host.as_deref())).and_then(|account| account.turnStates.get(&key)).cloned();
        if matches!(current, Some(TurnFeedback::Saving { .. }) | Some(TurnFeedback::Updating { .. })) {
            return;
        }
        let mut previous = current.as_ref().and_then(TurnFeedback::record).cloned();
        let toggling_off = previous.as_ref().map(|record| record.rating.as_str()) == Some(rating);
        let timer = self.accounts.get_mut(&account_key(host.as_deref())).and_then(|account| {
            account.thanks_deadlines.remove(&key);
            account.thanksTimers.remove(&key)
        });
        if let Some(handle) = timer {
            self.host.clear_timeout(handle);
            if let Some(record) = previous.clone() {
                if record.status.is_some() {
                    previous = Some(RecordedRating { status: None, ..record });
                }
            }
        }
        if rating == "down" && !toggling_off {
            if let Some((active_key, _)) = self.active_popover.clone() {
                if active_key != key {
                    self.close_popover(None, "dismissed");
                }
            }
            self.active_popover = Some((key.clone(), target.clone()));
        } else {
            let reason = if toggling_off && rating == "down" { "cancelled_rating" } else { "dismissed" };
            self.close_popover(None, reason);
        }
        let saving_rating = previous.as_ref().map(|record| record.rating.clone()).unwrap_or_else(|| rating.to_string());
        self.account_for(host.as_deref())
            .turnStates
            .insert(key.clone(), TurnFeedback::Saving { rating: saving_rating });

        if let Some(record) = previous.clone() {
            let cancelling_id = record.feedbackId;
            if let Some(host) = &host {
                if !self.owns_existing_rating(host) {
                    let base = reply_feedback_base(&action, self.elapsed(started_at), target, host_kind, Some(cancelling_id));
                    self.track_with("reply_feedback_action", merge_objects(base, outcome_props("aborted", Some(&aborted_failure()))));
                    return;
                }
            }
            if let Err(error) = api.update_feedback(cancelling_id, &cancel_update_body(), Some(&target.sessionId)) {
                self.rating_error(target, &key, host.as_deref(), &action, started_at, host_kind, Some(&record), &error, &signal);
                return;
            }
            if let Some(upload) = self.accounts.get_mut(&account_key(host.as_deref())).and_then(|account| account.sessionUploads.remove(&key)) {
                upload.abort();
            }
            previous = None;
            if signal.is_aborted() {
                let base = reply_feedback_base(&action, self.elapsed(started_at), target, host_kind, Some(cancelling_id));
                self.track_with("reply_feedback_action", merge_objects(base, outcome_props("aborted", Some(&aborted_failure()))));
                return;
            }
            if toggling_off {
                self.account_for(host.as_deref()).turnStates.remove(&key);
                let base = reply_feedback_base(&action, self.elapsed(started_at), target, host_kind, Some(cancelling_id));
                self.track_with("reply_feedback_action", merge_objects(base, outcome_props("succeeded", None)));
                return;
            }
        }
        self.account_for(host.as_deref())
            .turnStates
            .insert(key.clone(), TurnFeedback::Saving { rating: rating.to_string() });
        match api.create_feedback(&turn_feedback_body(target, rating, self.is_desktop)) {
            Ok(feedback_id) => {
                if signal.is_aborted() {
                    let base = reply_feedback_base(&action, self.elapsed(started_at), target, host_kind, Some(feedback_id));
                    self.track_with("reply_feedback_action", merge_objects(base, outcome_props("aborted", Some(&aborted_failure()))));
                    return;
                }
                self.account_for(host.as_deref()).turnStates.insert(
                    key.clone(),
                    TurnFeedback::Recorded {
                        record: RecordedRating { rating: rating.to_string(), feedbackId: feedback_id, status: initial_status(rating) },
                    },
                );
                let base = reply_feedback_base(&action, self.elapsed(started_at), target, host_kind, Some(feedback_id));
                self.track_with("reply_feedback_action", merge_objects(base, outcome_props("succeeded", None)));
                if rating == "up" {
                    self.expire_status(host.as_deref(), &key, feedback_id);
                }
            }
            Err(error) => self.rating_error(target, &key, host.as_deref(), &action, started_at, host_kind, previous.as_ref(), &error, &signal),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rating_error(
        &mut self,
        target: &TurnFeedbackTarget,
        key: &str,
        host: Option<&str>,
        action: &str,
        started_at: i64,
        host_kind: &str,
        previous: Option<&RecordedRating>,
        error: &FeedbackCallError,
        signal: &CancelFlag,
    ) {
        let classified = classify_feedback_client_error(&error.to_error_input(signal.is_aborted()));
        let base = reply_feedback_base(action, self.elapsed(started_at), target, host_kind, previous.map(|record| record.feedbackId));
        let outcome = failed_outcome(&classified);
        self.track_with("reply_feedback_action", merge_objects(base, outcome_props(outcome, Some(&classified))));
        if signal.is_aborted() {
            return;
        }
        match previous {
            None => {
                self.account_for(host).turnStates.remove(key);
            }
            Some(record) => {
                self.account_for(host).turnStates.insert(key.to_string(), TurnFeedback::Recorded { record: record.clone() });
            }
        }
        self.close_popover(Some(target), "error");
        if !self.handle_login_error(error, Some(&target.sessionId)) {
            let failure = error
                .access_failure_key()
                .unwrap_or(if previous.is_none() { "feedback.rateFailed" } else { "feedback.undoFailed" });
            self.host.show_feedback_error(failure, signal);
        }
    }

    /// `submitGlobal`: the created feedback id, or the rethrown error.
    pub fn submit_global(
        &mut self,
        input: &GlobalFeedbackInput,
        attachments: &[FeedbackAttachment],
        api: &mut dyn FeedbackWebApi,
    ) -> Result<Option<i64>, FeedbackCallError> {
        let started_at = self.host.now_ms();
        let signal = self.account_for(None).controller.clone();
        let session = attachments.iter().find_map(|item| match item {
            FeedbackAttachment::Session { session_id } => Some(session_id.clone()),
            _ => None,
        });
        let host = session.as_deref().and_then(|session_id| self.session_host(session_id));
        let submitter = self.active_account_id.clone();
        let upload_session = session.is_some();
        let upload_logs = attachments.iter().any(|item| matches!(item, FeedbackAttachment::Diagnostics | FeedbackAttachment::DiagnosticsFile { .. }));
        let media_count = attachments.iter().filter(|item| matches!(item, FeedbackAttachment::Media { .. })).count();
        let session_id = session.clone().or_else(|| input.session_id.clone());
        let host_kind = global_host_kind(session.is_some(), host.as_deref());

        match api.create_feedback(&global_feedback_body(input, self.is_desktop, upload_session, upload_logs)) {
            Ok(id) => {
                let base = global_submit_base(self.elapsed(started_at), upload_session, upload_logs, media_count, session_id.as_deref(), host_kind);
                if signal.is_aborted() {
                    let props = with_feedback_id(merge_objects(base, outcome_props("aborted", Some(&aborted_failure()))), Some(id));
                    self.track_with("feedback_submit_result", props);
                    return Ok(None);
                }
                let contact_account = submitter.clone().or_else(|| self.active_account_id.clone());
                persist_saved_contact(&mut self.host, contact_account.as_deref(), input.contact.as_deref());
                let authorize_session = match (&session, &host) {
                    (Some(session_id), Some(host)) => Some(AuthorizeSessionRequest {
                        session_id: session_id.clone(),
                        host: host.clone(),
                        check: AuthorizeSessionCheck::Submitter(submitter.clone()),
                    }),
                    _ => None,
                };
                self.host.show_feedback_receipt(&FeedbackReceiptRequest {
                    feedback_id: id,
                    attachments: attachments.to_vec(),
                    signal: FeedbackSignal::from_flag(signal.clone()),
                    host_id: host.clone(),
                    authorize_session,
                    global_feedback: true,
                });
                let base = global_submit_base(self.elapsed(started_at), upload_session, upload_logs, media_count, session_id.as_deref(), host_kind);
                self.track_with("feedback_submit_result", with_feedback_id(merge_objects(base, outcome_props("succeeded", None)), Some(id)));
                Ok(Some(id))
            }
            Err(error) => {
                let classified = classify_feedback_client_error(&error.to_error_input(signal.is_aborted()));
                let base = global_submit_base(self.elapsed(started_at), upload_session, upload_logs, media_count, session_id.as_deref(), host_kind);
                let outcome = failed_outcome(&classified);
                self.track_with("feedback_submit_result", merge_objects(base, outcome_props(outcome, Some(&classified))));
                if signal.is_aborted() {
                    return Ok(None);
                }
                self.handle_login_error(&error, None);
                Err(error)
            }
        }
    }

    /// `submitDetails`: the failure i18n key, or None on success or early exit.
    pub fn submit_details(
        &mut self,
        target: &TurnFeedbackTarget,
        details: &FeedbackDetails,
        api: &mut dyn FeedbackWebApi,
    ) -> Option<String> {
        if !self.require_login(Some(&target.sessionId)) {
            return None;
        }
        let key = turn_feedback_key(target);
        let host = self.session_host(&target.sessionId);
        let signal = self.account_for(host.as_deref()).controller.clone();
        let current = self.accounts.get(&account_key(host.as_deref())).and_then(|account| account.turnStates.get(&key)).cloned();
        let Some(TurnFeedback::Recorded { record }) = current else {
            return None;
        };
        if record.rating != "down" {
            return None;
        }
        let submitter = if host.is_none() { self.active_account_id.clone() } else { None };
        let started_at = self.host.now_ms();
        self.account_for(host.as_deref())
            .turnStates
            .insert(key.clone(), TurnFeedback::Updating { record: record.clone() });

        if let Some(host_id) = &host {
            if !self.owns_existing_rating(host_id) {
                let base = details_submit_base(self.elapsed(started_at), details.include_session, target, host.as_deref(), record.feedbackId);
                self.track_with("feedback_submit_result", merge_objects(base, outcome_props("aborted", Some(&aborted_failure()))));
                return None;
            }
        }
        if let Err(error) = api.update_feedback(record.feedbackId, &details_update_body(details), Some(&target.sessionId)) {
            let classified = classify_feedback_client_error(&error.to_error_input(signal.is_aborted()));
            let base = details_submit_base(self.elapsed(started_at), details.include_session, target, host.as_deref(), record.feedbackId);
            let outcome = failed_outcome(&classified);
            self.track_with("feedback_submit_result", merge_objects(base, outcome_props(outcome, Some(&classified))));
            if signal.is_aborted() {
                return None;
            }
            self.account_for(host.as_deref())
                .turnStates
                .insert(key.clone(), TurnFeedback::Recorded { record: record.clone() });
            if self.handle_login_error(&error, Some(&target.sessionId)) {
                return None;
            }
            let failure = error.access_failure_key().unwrap_or("feedback.submitFailed");
            self.host.show_feedback_error(failure, &signal);
            return Some(failure.to_string());
        }
        if signal.is_aborted() {
            let base = details_submit_base(self.elapsed(started_at), details.include_session, target, host.as_deref(), record.feedbackId);
            self.track_with("feedback_submit_result", merge_objects(base, outcome_props("aborted", Some(&aborted_failure()))));
            return None;
        }
        let contact_account = if host.is_none() {
            submitter.or_else(|| self.active_account_id.clone())
        } else {
            self.accounts.get(&account_key(host.as_deref())).and_then(|account| account.userId.clone())
        };
        persist_saved_contact(&mut self.host, contact_account.as_deref(), details.contact.as_deref());
        let base = details_submit_base(self.elapsed(started_at), details.include_session, target, host.as_deref(), record.feedbackId);
        self.track_with("feedback_submit_result", merge_objects(base, outcome_props("succeeded", None)));

        let session_upload = details.include_session.then(CancelFlag::new);
        self.account_for(host.as_deref()).turnStates.insert(
            key.clone(),
            TurnFeedback::Recorded { record: RecordedRating { status: Some("thanks".to_string()), ..record.clone() } },
        );
        if let Some(upload) = &session_upload {
            self.account_for(host.as_deref()).sessionUploads.insert(key.clone(), upload.clone());
        }
        self.close_popover(Some(target), "submitted");
        self.expire_status(host.as_deref(), &key, record.feedbackId);
        let attachments = match &session_upload {
            Some(_) => vec![FeedbackAttachment::Session { session_id: target.sessionId.clone() }],
            None => Vec::new(),
        };
        let authorize_session = host.clone().map(|host_id| AuthorizeSessionRequest {
            session_id: target.sessionId.clone(),
            host: host_id,
            check: AuthorizeSessionCheck::OwnsExisting,
        });
        self.host.show_feedback_receipt(&FeedbackReceiptRequest {
            feedback_id: record.feedbackId,
            attachments,
            signal: FeedbackSignal::combined(signal, session_upload),
            host_id: host,
            authorize_session,
            global_feedback: false,
        });
        None
    }
}

pub fn use_desktop_feedback<H: FeedbackHost>(host: H) -> DesktopFeedback<H> {
    DesktopFeedback::new(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Host {
        storage: HashMap<String, String>,
        now: i64,
        next_timer: u64,
        cleared: Vec<u64>,
        events: Vec<(String, Value)>,
        logins: usize,
        host_logins: Vec<String>,
        errors: Vec<String>,
        receipts: Vec<FeedbackReceiptRequest>,
        config_unavailable: bool,
    }

    impl FeedbackHost for Host {
        fn storage_get(&mut self, key: &str) -> Option<String> {
            self.storage.get(key).cloned()
        }
        fn storage_set(&mut self, key: &str, value: &str) {
            self.storage.insert(key.to_string(), value.to_string());
        }
        fn storage_remove(&mut self, key: &str) {
            self.storage.remove(key);
        }
        fn now_ms(&self) -> i64 {
            self.now
        }
        fn set_timeout(&mut self, _: u64) -> u64 {
            self.next_timer += 1;
            self.next_timer
        }
        fn clear_timeout(&mut self, handle: u64) {
            self.cleared.push(handle);
        }
        fn track(&mut self, event: &str, properties: &Value) {
            self.events.push((event.to_string(), properties.clone()));
        }
        fn open_login(&mut self) {
            self.logins += 1;
        }
        fn open_host_login(&mut self, host_id: &str) {
            self.host_logins.push(host_id.to_string());
        }
        fn show_feedback_error(&mut self, failure_key: &str, _: &CancelFlag) {
            self.errors.push(failure_key.to_string());
        }
        fn show_feedback_receipt(&mut self, request: &FeedbackReceiptRequest) {
            self.receipts.push(request.clone());
        }
        fn client_config_available(&self, _: Option<&str>) -> bool {
            !self.config_unavailable
        }
    }

    #[derive(Default)]
    struct FakeApi {
        created: Vec<Value>,
        updated: Vec<(i64, Value, Option<String>)>,
        create_error: Option<FeedbackCallError>,
        update_error: Option<FeedbackCallError>,
        user_info: Option<String>,
        next_id: i64,
    }

    impl FeedbackWebApi for FakeApi {
        fn create_feedback(&mut self, body: &Value) -> Result<i64, FeedbackCallError> {
            self.created.push(body.clone());
            if let Some(error) = &self.create_error {
                return Err(error.clone());
            }
            self.next_id += 1;
            Ok(self.next_id)
        }
        fn update_feedback(&mut self, feedback_id: i64, body: &Value, session_id: Option<&str>) -> Result<(), FeedbackCallError> {
            self.updated.push((feedback_id, body.clone(), session_id.map(str::to_string)));
            match &self.update_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            }
        }
        fn get_user_info(&mut self) -> Result<Option<String>, FeedbackCallError> {
            Ok(self.user_info.clone())
        }
    }

    fn target() -> TurnFeedbackTarget {
        TurnFeedbackTarget { sessionId: "s1".into(), turnId: "t1".into(), replyId: "r1".into() }
    }

    fn feedback() -> DesktopFeedback<Host> {
        DesktopFeedback::new(Host::default())
    }

    fn none_key() -> Option<String> {
        None
    }

    fn storage_of(feedback: &DesktopFeedback<Host>) -> &HashMap<String, String> {
        &feedback.host.storage
    }

    #[core::prelude::v1::test]
    fn parses_contacts_like_the_zod_schema() {
        assert_eq!(parse_feedback_contact("   "), FeedbackContactParseResult { ok: true, value: None });
        assert_eq!(parse_feedback_contact(" a@b.co "), FeedbackContactParseResult { ok: true, value: Some("a@b.co".into()) });
        for invalid in ["nope", "@b.co", ".a@b.co", "a..b@c.co", "a@b", "a@b.c", "a@-b.co", "a b@c.co", "a.@b.co"] {
            assert!(!parse_feedback_contact(invalid).ok, "{invalid}");
        }
        assert!(is_zod_email("first.last+tag@sub.example.com"));
        assert!(is_zod_email("o'brien@mail.example.org"));
        assert!(is_zod_email("A@B.CO"));
        assert!(!is_zod_email("a@b.c1"));
        let long = format!("{}@b.co", "a".repeat(250));
        assert!(!parse_feedback_contact(&long).ok);
        assert!(parse_feedback_contact(&format!("{}@b.co", "a".repeat(249))).ok);
    }

    #[core::prelude::v1::test]
    fn parses_the_feedback_form() {
        let valid = json!({
            "version": 1,
            "reply_reasons": {
                "negative": [{ "id": "bug", "label": { "zh": " 问题 ", "en": "Bug" } }],
                "positive": [{ "id": "great", "label": { "zh": "好", "en": "Great" } }],
            },
            "learn_more_url": { "en": "https://example.com/guide", "zh": "http://insecure.example" },
        });
        let form = parse_feedback_form(&valid).expect("valid form");
        assert_eq!(form.negative[0].label.zh, "问题");
        let guide = form.learn_more_url.expect("guide object");
        assert_eq!(guide.en.as_deref(), Some("https://example.com/guide"));
        assert_eq!(guide.zh, None, "http is dropped, not fatal");
        assert!(parse_feedback_form(&json!({ "version": 2, "reply_reasons": { "negative": [], "positive": [] } })).is_none());
        assert!(parse_feedback_form(&json!({
            "version": 1,
            "reply_reasons": { "negative": [{ "id": "dup", "label": { "zh": "a", "en": "a" } }, { "id": "dup", "label": { "zh": "b", "en": "b" } }], "positive": [] },
        })).is_none());
        let too_many: Vec<Value> = (0..13).map(|i| json!({ "id": format!("r{i}"), "label": { "zh": "a", "en": "a" } })).collect();
        assert!(parse_feedback_form(&json!({ "version": 1, "reply_reasons": { "negative": too_many, "positive": [] } })).is_none());
        assert!(parse_feedback_form(&json!({
            "version": 1,
            "reply_reasons": { "negative": [{ "id": "Bad Id", "label": { "zh": "a", "en": "a" } }], "positive": [] },
        })).is_none());
        assert!(parse_feedback_form(&json!({
            "version": 1,
            "reply_reasons": { "negative": [{ "id": "ok", "label": { "zh": " ", "en": "a" } }], "positive": [] },
        })).is_none(), "blank labels are rejected");
    }

    #[core::prelude::v1::test]
    fn persists_contacts_per_account() {
        let mut host = Host::default();
        persist_saved_contact(&mut host, None, Some("a@b.co"));
        assert!(host.storage.is_empty(), "no account, no write");
        persist_saved_contact(&mut host, Some("u1"), Some("  a@b.co "));
        assert_eq!(read_saved_contacts(&mut host).get("u1").map(String::as_str), Some("a@b.co"));
        persist_saved_contact(&mut host, Some("u2"), Some("invalid"));
        assert!(!read_saved_contacts(&mut host).contains_key("u2"));
        persist_saved_contact(&mut host, Some("u2"), Some("c@d.io"));
        assert_eq!(load_saved_contact(&mut host, Some("u1")), "a@b.co");
        assert_eq!(load_saved_contact(&mut host, Some("u2")), "c@d.io");
        assert_eq!(load_saved_contact(&mut host, Some("missing")), "");
        assert_eq!(load_saved_contact(&mut host, None), "");
        host.storage.insert(FEEDBACK_CONTACT_STORAGE_KEY.into(), "not json".into());
        assert!(read_saved_contacts(&mut host).is_empty());
        host.storage.clear();
        persist_saved_contact(&mut host, Some("u1"), Some("a@b.co"));
        persist_saved_contact(&mut host, Some("u2"), Some("c@d.io"));
        persist_saved_contact(&mut host, Some("u1"), Some("  "));
        assert!(host.storage.contains_key(FEEDBACK_CONTACT_STORAGE_KEY));
        persist_saved_contact(&mut host, Some("u2"), None);
        assert!(!host.storage.contains_key(FEEDBACK_CONTACT_STORAGE_KEY), "last contact removes the key");
    }

    #[core::prelude::v1::test]
    fn builds_turn_targets_and_keys() {
        let mut turn = ChatTurn::default();
        assert_eq!(feedback_turn_target(Some("s1"), Some(&turn)), None, "no source ids");
        turn.sourceTurnId = "t1".into();
        turn.sourceReplyId = "r1".into();
        assert_eq!(feedback_turn_target(None, Some(&turn)), None);
        let target = feedback_turn_target(Some("s1"), Some(&turn)).unwrap();
        assert_eq!(target, TurnFeedbackTarget { sessionId: "s1".into(), turnId: "t1".into(), replyId: "r1".into() });
        assert_eq!(turn_feedback_key(&target), r#"["s1","t1","r1"]"#);
    }

    #[core::prelude::v1::test]
    fn unavailable_device_api_never_caches_a_form() {
        let mut feedback = feedback();
        feedback.host.config_unavailable = true;
        let request = feedback.begin_form_revalidation(None);
        feedback.apply_form_revalidation(None, request, Some(&json!({ "version": 1, "reply_reasons": { "negative": [], "positive": [] } })));
        assert!(feedback.form_cache.is_empty(), "a host without the device API never gets a cached form");
    }

    #[core::prelude::v1::test]
    fn caches_forms_and_revalidates_when_stale() {
        let mut feedback = feedback();
        feedback.host.now = 1_000;
        let request = feedback.begin_form_revalidation(None);
        assert_eq!(feedback.begin_form_revalidation(None), request, "an inflight request is reused");
        feedback.apply_form_revalidation(None, request, Some(&json!({ "version": 1, "reply_reasons": { "negative": [], "positive": [] } })));
        assert!(feedback.peek_form(None).is_some());
        assert_eq!(feedback.form_cache[&none_key()].fetchedAt, Some(1_000));
        feedback.host.now = 1_000 + FEEDBACK_FORM_STALE_MS - 1;
        assert!(feedback.load_form(None).is_some());
        assert!(feedback.form_cache[&none_key()].inflight.is_none(), "fresh entry does not revalidate");
        feedback.host.now = 1_000 + FEEDBACK_FORM_STALE_MS;
        assert!(feedback.load_form(None).is_some());
        assert!(feedback.form_cache[&none_key()].inflight.is_some(), "stale entry revalidates in the background");
        let stale_request = feedback.form_cache[&none_key()].inflight.unwrap();
        feedback.apply_form_revalidation(None, stale_request, None);
        assert!(feedback.peek_form(None).is_some(), "a failed refresh keeps the old value");
        assert!(feedback.form_cache[&none_key()].inflight.is_none());
    }

    #[core::prelude::v1::test]
    fn stale_form_results_are_ignored_and_failed_first_loads_drop_the_entry() {
        let mut feedback = feedback();
        let request = feedback.begin_form_revalidation(Some("host"));
        feedback.apply_form_revalidation(Some("host"), request + 99, Some(&json!({ "version": 1, "reply_reasons": { "negative": [], "positive": [] } })));
        assert_eq!(feedback.form_cache[&Some("host".to_string())].inflight, Some(request), "a stale request cannot apply");
        assert!(feedback.peek_form(None).is_none());
        feedback.apply_form_revalidation(Some("host"), request, Some(&json!({ "version": 9 })));
        assert!(!feedback.form_cache.contains_key(&Some("host".to_string())));
    }

    #[core::prelude::v1::test]
    fn prefetch_and_login_follow_host_accounts() {
        let mut feedback = feedback();
        assert!(feedback.prefetch_allowed(None));
        feedback.signed_in = false;
        assert!(!feedback.prefetch_allowed(None));
        assert!(!feedback.require_login(None));
        assert_eq!(feedback.host.logins, 1);
        feedback.signed_in = true;
        assert!(feedback.require_login(None));
        feedback.host_accounts.insert("h1".into(), "signedOut".into());
        feedback.session_hosts.insert("s1".into(), "h1".into());
        assert!(!feedback.prefetch_allowed(Some("s1")));
        assert!(!feedback.require_login(Some("s1")));
        assert_eq!(feedback.host.host_logins, vec!["h1".to_string()]);
        assert_eq!(feedback.host_kind(Some("s1")), "ssh");
        assert_eq!(feedback.host_kind(Some("other")), "local");
        assert_eq!(feedback.host_kind(None), "none");
        assert!(feedback.handle_login_error(&FeedbackCallError::api(KIMI_AUTH_REQUIRED_CODE), None));
        assert!(!feedback.handle_login_error(&FeedbackCallError::api(KIMI_AUTH_REJECTED_CODE), None));
        assert!(!feedback.handle_login_error(&FeedbackCallError::default(), None));
        feedback.on_host_accounts_change(&std::collections::BTreeMap::from([("h1".to_string(), "signedIn".to_string())]));
        assert!(feedback.require_login(Some("s1")));
    }

    #[core::prelude::v1::test]
    fn sign_out_clears_state_and_bumps_epoch() {
        let mut feedback = feedback();
        feedback.account_for(None).turnStates.insert(
            turn_feedback_key(&target()),
            TurnFeedback::Recorded { record: RecordedRating { rating: "down".into(), feedbackId: 7, status: None } },
        );
        feedback.active_popover = Some((turn_feedback_key(&target()), target()));
        feedback.on_auth_change(false, None, true);
        assert_eq!(feedback.account_epoch, 1);
        assert!(feedback.accounts.is_empty());
        assert!(feedback.active_popover.is_none());
        assert_eq!(feedback.popover_close_meta.as_ref().map(|meta| (meta.1.as_str(), meta.2)), Some(("account_switched", Some(7))));
        feedback.on_auth_change(true, Some("u1"), false);
        assert_eq!(feedback.active_account_id.as_deref(), Some("u1"));
        feedback.on_auth_change(true, Some("u2"), true);
        assert_eq!(feedback.account_epoch, 2, "switching accounts clears the local account");
        assert_eq!(feedback.active_account_id.as_deref(), Some("u2"));
    }

    #[core::prelude::v1::test]
    fn choose_rating_records_and_toggles_off() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let t = target();
        feedback.choose_rating(&t, "down", &mut api);
        assert!(feedback.is_popover_open(Some(&t)));
        assert_eq!(api.created.len(), 1);
        assert_eq!(api.created[0]["kind"], "turn");
        assert_eq!(api.created[0]["rating"], "down");
        assert_eq!(api.created[0]["client"], "desktop");
        assert_eq!(feedback.state(Some(&t)), Some(TurnFeedback::Recorded { record: RecordedRating { rating: "down".into(), feedbackId: 1, status: None } }));

        feedback.choose_rating(&t, "down", &mut api);
        assert!(!feedback.is_popover_open(Some(&t)));
        assert_eq!(feedback.popover_close_meta.as_ref().map(|meta| meta.1.as_str()), Some("cancelled_rating"));
        assert_eq!(api.updated.len(), 1);
        assert_eq!(api.updated[0], (1, json!({ "kind": "cancel" }), Some("s1".to_string())));
        assert_eq!(feedback.state(Some(&t)), None);
    }

    #[core::prelude::v1::test]
    fn choose_rating_switches_popover_and_up_expires_thanks() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let first = target();
        let second = TurnFeedbackTarget { sessionId: "s1".into(), turnId: "t2".into(), replyId: "r2".into() };
        feedback.choose_rating(&first, "down", &mut api);
        feedback.choose_rating(&second, "down", &mut api);
        assert!(feedback.is_popover_open(Some(&second)));
        assert_eq!(feedback.popover_close_meta.as_ref().map(|meta| meta.1.as_str()), Some("dismissed"));
        feedback.choose_rating(&second, "up", &mut api);
        assert!(!feedback.is_popover_open(Some(&second)));
        assert_eq!(feedback.accounts[&none_key()].thanksTimers.len(), 1);
        let key = turn_feedback_key(&second);
        feedback.on_thanks_timer(None, &key, 999);
        assert_eq!(feedback.state(Some(&second)).and_then(|state| state.record().and_then(|record| record.status.clone())), Some("thanks".into()));
        // Both accounts share the timer map, so the callback clears whichever
        // timer entry it is given; the status only drops for the same id.
        feedback.on_thanks_timer(None, &key, 3);
        assert!(feedback.accounts[&none_key()].thanksTimers.is_empty());
        assert_eq!(feedback.state(Some(&second)), Some(TurnFeedback::Recorded { record: RecordedRating { rating: "up".into(), feedbackId: 3, status: None } }));
    }

    #[core::prelude::v1::test]
    fn failed_rating_restores_or_drops_the_record() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let t = target();
        feedback.choose_rating(&t, "down", &mut api);
        api.update_error = Some(FeedbackCallError::api(500));
        feedback.choose_rating(&t, "up", &mut api);
        assert_eq!(feedback.state(Some(&t)), Some(TurnFeedback::Recorded { record: RecordedRating { rating: "down".into(), feedbackId: 1, status: None } }));
        assert_eq!(feedback.host.errors.last().map(String::as_str), Some("feedback.undoFailed"));
        assert_eq!(feedback.popover_close_meta.as_ref().map(|meta| meta.1.as_str()), Some("dismissed"), "the up click closed it; the error close no-ops");
        api.update_error = None;
        api.create_error = Some(FeedbackCallError::api(500));
        feedback.choose_rating(&t, "up", &mut api);
        assert_eq!(feedback.state(Some(&t)), None);
        assert_eq!(feedback.host.errors.last().map(String::as_str), Some("feedback.rateFailed"));
    }

    #[core::prelude::v1::test]
    fn auth_required_rating_failure_opens_login() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        api.create_error = Some(FeedbackCallError::api(KIMI_AUTH_REQUIRED_CODE));
        feedback.choose_rating(&target(), "down", &mut api);
        assert_eq!(feedback.host.logins, 1);
        assert!(feedback.host.errors.is_empty());
        assert!(feedback.accounts[&none_key()].turnStates.is_empty());
    }

    #[core::prelude::v1::test]
    fn consume_popover_close_falls_back_to_unmounted() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let t = target();
        feedback.choose_rating(&t, "down", &mut api);
        feedback.close_popover(Some(&t), "left_chat");
        assert_eq!(feedback.consume_popover_close(&t), ("left_chat".to_string(), Some(1)));
        assert_eq!(feedback.consume_popover_close(&t), ("unmounted".to_string(), Some(1)));
        let other = TurnFeedbackTarget { sessionId: "s1".into(), turnId: "t2".into(), replyId: "r2".into() };
        assert_eq!(feedback.consume_popover_close(&other), ("unmounted".to_string(), None));
    }

    #[core::prelude::v1::test]
    fn details_only_apply_to_a_recorded_down_rating() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let t = target();
        let details = FeedbackDetails { reasons: vec!["bug".into()], content: "  broken  ".into(), contact: Some(" a@b.co ".into()), include_session: true };
        assert_eq!(feedback.submit_details(&t, &details, &mut api), None);
        assert!(api.updated.is_empty());
        feedback.choose_rating(&t, "down", &mut api);
        assert_eq!(feedback.submit_details(&t, &details, &mut api), None);
        assert_eq!(api.updated[0].1, json!({ "kind": "details", "reasons": ["bug"], "content": "broken", "contact": "a@b.co", "upload_session": true }));
        assert_eq!(feedback.state(Some(&t)), Some(TurnFeedback::Recorded { record: RecordedRating { rating: "down".into(), feedbackId: 1, status: Some("thanks".into()) } }));
        assert_eq!(feedback.host.receipts.len(), 1);
        assert_eq!(feedback.host.receipts[0].attachments, vec![FeedbackAttachment::Session { session_id: "s1".into() }]);
        assert!(feedback.host.storage.is_empty(), "no account id, no contact write");
    }

    #[core::prelude::v1::test]
    fn details_failure_restores_and_reports() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let t = target();
        feedback.choose_rating(&t, "down", &mut api);
        api.update_error = Some(FeedbackCallError::api(500));
        assert_eq!(feedback.submit_details(&t, &FeedbackDetails::default(), &mut api), Some("feedback.submitFailed".to_string()));
        assert_eq!(feedback.state(Some(&t)), Some(TurnFeedback::Recorded { record: RecordedRating { rating: "down".into(), feedbackId: 1, status: None } }));
        assert_eq!(feedback.host.errors, vec!["feedback.submitFailed".to_string()]);
    }

    #[core::prelude::v1::test]
    fn submit_global_tracks_and_shows_receipt() {
        let mut feedback = feedback();
        feedback.active_account_id = Some("u1".into());
        let mut api = FakeApi::default();
        let input = GlobalFeedbackInput {
            source: GlobalFeedbackSource::Sidebar,
            category: "bug".into(),
            content: "x".into(),
            contact: Some("a@b.co".into()),
            session_id: None,
        };
        let attachments = vec![FeedbackAttachment::Session { session_id: "s1".into() }, FeedbackAttachment::Diagnostics];
        feedback.session_hosts.insert("s1".into(), "h1".into());
        assert_eq!(feedback.submit_global(&input, &attachments, &mut api), Ok(Some(1)));
        assert_eq!(api.created[0]["source"], "sidebar");
        assert_eq!(api.created[0]["upload_session"], true);
        assert_eq!(api.created[0]["upload_logs"], true);
        assert_eq!(feedback.host.receipts[0].host_id.as_deref(), Some("h1"));
        assert_eq!(feedback.host.receipts[0].authorize_session.as_ref().map(|request| request.host.as_str()), Some("h1"));
        assert_eq!(storage_of(&feedback)[FEEDBACK_CONTACT_STORAGE_KEY].as_str(), r#"{"u1":"a@b.co"}"#);
        let (_, props) = feedback.host.events.last().unwrap();
        assert_eq!(props["outcome"], "succeeded");
        assert_eq!(props["host_kind"], "ssh");
        assert_eq!(props["feedback_id"], 1);
        assert_eq!(props["media_count"], 0);
    }

    #[core::prelude::v1::test]
    fn submit_global_aborted_after_create_is_dropped() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        feedback.account_for(None).controller.abort();
        assert_eq!(feedback.submit_global(&GlobalFeedbackInput::default(), &[], &mut api), Ok(None));
        let (event, props) = feedback.host.events.last().unwrap();
        assert_eq!(event.as_str(), "feedback_submit_result");
        assert_eq!(props["outcome"], "aborted");
        assert_eq!(props["error_class"], "aborted");
        assert_eq!(props["feedback_id"], 1);
        assert!(feedback.host.receipts.is_empty());
    }

    #[core::prelude::v1::test]
    fn submit_global_rethrows_and_reports_login_errors() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        api.create_error = Some(FeedbackCallError::api(KIMI_AUTH_REQUIRED_CODE));
        let result = feedback.submit_global(&GlobalFeedbackInput::default(), &[], &mut api);
        assert_eq!(result, Err(FeedbackCallError::api(KIMI_AUTH_REQUIRED_CODE)));
        assert_eq!(feedback.host.logins, 1);
        let (_, props) = feedback.host.events.last().unwrap();
        assert_eq!(props["outcome"], "failed");
        assert_eq!(props["error_class"], "auth_required");
        assert_eq!(props["error_code"].as_str(), Some("40111"));
    }

    #[core::prelude::v1::test]
    fn host_identity_mismatch_clears_the_account() {
        let mut feedback = feedback();
        feedback.host_user_ids.insert("h1".into(), "u2".into());
        feedback.accounts.insert(Some("h1".into()), FeedbackAccount { identity: Some("u1".into()), ..Default::default() });
        assert!(!feedback.owns_existing_rating("h1"));
        assert!(feedback.accounts.is_empty());
        feedback.host_user_ids.insert("h1".into(), "u3".into());
        assert!(feedback.owns_existing_rating("h1"));
        assert_eq!(feedback.accounts[&Some("h1".to_string())].userId.as_deref(), Some("u3"));
    }

    #[core::prelude::v1::test]
    fn authorize_session_checks_submitter_or_ownership() {
        let mut feedback = feedback();
        let mut api = FakeApi::default();
        let request = AuthorizeSessionRequest {
            session_id: "s1".into(),
            host: "h1".into(),
            check: AuthorizeSessionCheck::Submitter(Some("u1".into())),
        };
        feedback.host_user_ids.insert("h1".into(), "u2".into());
        assert!(feedback.authorize_session(&request, &mut api).is_none());
        feedback.host_user_ids.insert("h1".into(), "u1".into());
        assert!(feedback.authorize_session(&request, &mut api).is_some());
        let fallback = AuthorizeSessionRequest { check: AuthorizeSessionCheck::Submitter(None), ..request.clone() };
        api.user_info = Some("u9".into());
        assert!(feedback.authorize_session(&fallback, &mut api).is_none());
        api.user_info = Some("u1".into());
        assert!(feedback.authorize_session(&fallback, &mut api).is_some());
        let owns = AuthorizeSessionRequest { check: AuthorizeSessionCheck::OwnsExisting, ..request };
        feedback.host_accounts.insert("h1".into(), "signedOut".into());
        assert!(feedback.authorize_session(&owns, &mut api).is_none(), "signed-out host blocks");
        feedback.host_accounts.insert("h1".into(), "signedIn".into());
        assert!(feedback.authorize_session(&owns, &mut api).is_some());
    }

    #[core::prelude::v1::test]
    fn saved_contact_follows_the_host_identity() {
        let mut feedback = feedback();
        feedback.host.storage.insert(FEEDBACK_CONTACT_STORAGE_KEY.into(), json!({ "u1": "a@b.co" }).to_string());
        assert_eq!(feedback.saved_contact(None), "", "no account id means no saved contact");
        feedback.active_account_id = Some("u1".into());
        assert_eq!(feedback.saved_contact(None), "a@b.co");
        feedback.session_hosts.insert("s1".into(), "h1".into());
        assert_eq!(feedback.saved_contact(Some("s1")), "", "the host user id is not known yet");
        feedback.host_user_ids.insert("h1".into(), "u1".into());
        assert_eq!(feedback.saved_contact(Some("s1")), "a@b.co");
        assert_eq!(feedback.accounts[&Some("h1".to_string())].userId.as_deref(), Some("u1"));
        feedback.host_accounts.insert("h1".into(), "signedOut".into());
        assert_eq!(feedback.saved_contact(Some("s1")), "");
        feedback.host_accounts.clear();
        feedback.signed_in = false;
        assert_eq!(feedback.saved_contact(None), "", "signed out clears the local contact");
    }

    #[core::prelude::v1::test]
    fn combines_abort_signals() {
        let primary = CancelFlag::new();
        let secondary = CancelFlag::new();
        let signal = FeedbackSignal { primary: Some(primary.clone()), secondary: Some(secondary.clone()) };
        assert!(!signal.is_aborted());
        secondary.abort();
        assert!(signal.is_aborted());
        let only = FeedbackSignal::from_flag(primary);
        assert!(!only.is_aborted());
        assert_eq!(FeedbackSignal::default().is_aborted(), false);
    }

    #[core::prelude::v1::test]
    fn builds_telemetry_and_request_shapes() {
        assert_eq!(global_host_kind(false, None), "none");
        assert_eq!(global_host_kind(true, None), "local");
        assert_eq!(global_host_kind(true, Some("h1")), "ssh");
        let input = GlobalFeedbackInput { source: GlobalFeedbackSource::Menu, category: "bug".into(), content: "x".into(), contact: Some("a@b.co".into()), session_id: Some("s1".into()) };
        let body = global_feedback_body(&input, true, false, true);
        assert_eq!(body["client"], "desktop");
        assert_eq!(body["source"], "menu");
        assert_eq!(body["upload_session"], false);
        assert_eq!(body["upload_logs"], true);
        assert_eq!(global_feedback_body(&GlobalFeedbackInput::default(), false, true, false)["client"], "web");
        assert_eq!(GlobalFeedbackSource::parse("command"), Some(GlobalFeedbackSource::Command));
        assert_eq!(GlobalFeedbackSource::parse("bogus"), None);

        let t = target();
        let base = reply_feedback_base("down", 12, &t, "local", Some(7));
        assert_eq!(base, json!({ "action": "down", "duration_ms": 12, "session_id": "s1", "turn_id": "t1", "reply_id": "r1", "host_kind": "local", "feedback_id": 7 }));
        assert_eq!(reply_feedback_base("up", 0, &t, "ssh", None).get("feedback_id"), None);
        assert_eq!(rating_action(Some(&"down".to_string()), "down"), "cancel");
        assert_eq!(rating_action(Some(&"up".to_string()), "down"), "down");
        assert_eq!(rating_action(None, "up"), "up");

        let classified = FeedbackClientFailure { error_class: "access_denied".into(), error_code: Some("40112".into()), http_status: None };
        assert_eq!(outcome_props("failed", Some(&classified)), json!({ "outcome": "failed", "error_class": "access_denied", "error_code": "40112" }));
        assert_eq!(outcome_props("succeeded", None), json!({ "outcome": "succeeded" }));
        assert_eq!(failed_outcome(&classified), "failed");
        assert_eq!(failed_outcome(&FeedbackClientFailure { error_class: "aborted".into(), ..Default::default() }), "aborted");

        let details = details_submit_base(4, true, &t, Some("h1"), 7);
        assert_eq!(details["kind"], "turn_details");
        assert_eq!(details["host_kind"], "ssh");
        assert_eq!(details_submit_base(0, false, &t, None, 1)["host_kind"], "local");
        let global = global_submit_base(3, true, false, 2, Some("s1"), "ssh");
        assert_eq!(global, json!({ "kind": "global", "duration_ms": 3, "upload_session": true, "upload_logs": false, "media_count": 2, "session_id": "s1", "host_kind": "ssh" }));
        assert_eq!(global_submit_base(0, false, false, 0, None, "none").get("session_id"), None);
        assert_eq!(details_update_body(&FeedbackDetails::default()), json!({ "kind": "details", "reasons": [], "upload_session": false }));
        assert_eq!(turn_feedback_body(&t, "up", false)["client"], "web");
    }

    #[core::prelude::v1::test]
    fn access_failure_key_matches_rejected_code() {
        assert_eq!(feedback_access_failure_key(Some(KIMI_AUTH_REJECTED_CODE)), Some("feedback.accessDenied"));
        assert_eq!(feedback_access_failure_key(Some(KIMI_AUTH_REQUIRED_CODE)), None);
        assert_eq!(feedback_access_failure_key(None), None);
        let error = DaemonError::Api(DaemonApiError::new(Some(KIMI_AUTH_REJECTED_CODE), "denied", "req"));
        assert_eq!(feedback_access_failure_key_for_error(&error), Some("feedback.accessDenied"));
        assert_eq!(feedback_access_failure_key_for_error(&DaemonError::Other { name: None, message: "x".into() }), None);
    }

    #[core::prelude::v1::test]
    fn feedback_reason_ids_follow_the_schema() {
        assert!(is_feedback_reason_id("bug"));
        assert!(is_feedback_reason_id("a_b-c9"));
        assert!(!is_feedback_reason_id("Bug"));
        assert!(!is_feedback_reason_id("9bug"));
        assert!(!is_feedback_reason_id(""));
        assert!(!is_feedback_reason_id(&"a".repeat(65)));
        assert!(is_feedback_reason_id(&"a".repeat(64)));
    }
}
